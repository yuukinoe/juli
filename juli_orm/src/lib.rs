extern crate proc_macro;

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{
    AttributeArgs, Data, DeriveInput, Fields, Ident, Lit, Meta, NestedMeta, Type, parse_macro_input,
};

#[proc_macro_attribute]
pub fn juli_register_fields(_args: TokenStream, input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let struct_name = input.ident.to_string();

    let fields = if let Data::Struct(data_struct) = &input.data {
        if let Fields::Named(fields_named) = &data_struct.fields {
            fields_named
                .named
                .iter()
                .map(|field| {
                    let field_name = field.ident.as_ref().unwrap().to_string();
                    let field_type = extract_type_string(&field.ty);
                    (field_name, field_type)
                })
                .collect::<Vec<_>>()
        } else {
            vec![]
        }
    } else {
        vec![]
    };
    juli_orm_core::register_fields(struct_name, fields);

    TokenStream::from(quote! {
        #input
    })
}

fn extract_type_string(ty: &Type) -> String {
    match ty {
        Type::Path(type_path) => {
            let mut type_str = String::new();

            let segments: Vec<String> = type_path
                .path
                .segments
                .iter()
                .map(|seg| {
                    let mut seg_str = seg.ident.to_string();

                    if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
                        let args_str: Vec<String> = args
                            .args
                            .iter()
                            .map(|arg| match arg {
                                syn::GenericArgument::Type(ty) => extract_type_string(ty),
                                syn::GenericArgument::Lifetime(lifetime) => {
                                    lifetime.ident.to_string()
                                }
                                _ => "Unknown".to_string(),
                            })
                            .collect();
                        seg_str.push_str(&format!("<{}>", args_str.join(", ")));
                    }

                    seg_str
                })
                .collect();
            type_str.push_str(&segments.join("::"));

            type_str
        }
        Type::Reference(type_ref) => {
            format!("&{}", extract_type_string(&type_ref.elem))
        }
        Type::Slice(type_slice) => {
            format!("[{}]", extract_type_string(&type_slice.elem))
        }
        Type::Array(_type_array) => {
            format!("[Array]")
        }
        _ => "Unknown".to_string(),
    }
}

fn extract_foreign_key_target_type(field_type: &str) -> String {
    use regex::Regex;

    let re = Regex::new(r"ForeignKey<([^<>]+)>").unwrap();

    if let Some(captures) = re.captures(field_type) {
        if let Some(target_match) = captures.get(1) {
            let result = target_match.as_str().trim().to_string();

            return result;
        }
    }

    String::new()
}

fn get_struct_fields_from_name(type_name: &str) -> Vec<(String, String)> {
    let registry_fields = juli_orm_core::get_struct_fields_from_name(type_name);
    if !registry_fields.is_empty() {
        return registry_fields;
    }

    vec![]
}

fn collect_fetch_paths(type_name: &str, prefix: Option<String>) -> Vec<String> {
    let mut fetch_paths = Vec::new();
    let fields = get_struct_fields_from_name(type_name);

    if fields.is_empty() {
        return fetch_paths;
    }

    for (field_name, field_type) in fields {
        let is_fk = if field_type.starts_with("ForeignKey<") {
            true
        } else if field_type.starts_with("Option<ForeignKey<") {
            true
        } else if field_type.starts_with("Vec<ForeignKey<") {
            true
        } else if field_type.starts_with("Option<Vec<ForeignKey<") {
            true
        } else {
            false
        };

        if is_fk {
            let target_type = extract_foreign_key_target_type(&field_type);

            if target_type.is_empty() {
                continue;
            }

            let path = if let Some(ref p) = prefix {
                format!("{}.{}", p, field_name)
            } else {
                field_name.clone()
            };

            fetch_paths.push(path.clone());

            let nested = collect_fetch_paths(&target_type, Some(path));
            fetch_paths.extend(nested);
        }
    }
    fetch_paths
}

#[proc_macro_attribute]
pub fn juli_model(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as AttributeArgs);
    let input = parse_macro_input!(input as DeriveInput);
    let struct_name = &input.ident;
    let mut foreign_keys: Vec<(String, Ident)> = vec![];
    let mut table_name = None;

    for arg in args {
        if let NestedMeta::Meta(Meta::NameValue(nv)) = &arg {
            if nv.path.is_ident("table") {
                if let Lit::Str(litstr) = &nv.lit {
                    table_name = Some(litstr.value());
                }
            }
        } else if let NestedMeta::Meta(Meta::List(meta_list)) = &arg {
            if meta_list.path.is_ident("foreign_keys") {
                for nested in &meta_list.nested {
                    if let NestedMeta::Meta(Meta::NameValue(nv)) = nested {
                        let field = nv.path.get_ident().unwrap().to_string();
                        if let Lit::Str(val) = &nv.lit {
                            let type_ident: Ident =
                                syn::parse_str(&val.value()).expect("Invalid type name");
                            foreign_keys.push((field, type_ident));
                        }
                    }
                }
            }
        }
    }

    let table_name = match table_name {
        Some(e) => e,
        _ => format!("{}", struct_name).to_string().to_lowercase(),
    };

    let fields = if let Data::Struct(data_struct) = &input.data {
        if let Fields::Named(fields_named) = &data_struct.fields {
            fields_named.named.iter().collect::<Vec<_>>()
        } else {
            panic!("Only named fields supported");
        }
    } else {
        panic!("Only structs supported");
    };

    let builder_name = format_ident!("{}Query", struct_name);
    let manager_name = format_ident!("{}Manager", struct_name);
    let create_name = format_ident!("Create{}", struct_name);
    let create_with_id_name = format_ident!("Create{}WithId", struct_name);
    let manager_struct_name = format_ident!("{}ManagerStruct", struct_name);
    let mut manager_field_defs: Vec<proc_macro2::TokenStream> = vec![];
    let mut struct_to_manager_conversions: Vec<proc_macro2::TokenStream> = vec![];

    let mut where_methods: Vec<proc_macro2::TokenStream> = vec![];
    let mut foreign_key_where_methods: Vec<proc_macro2::TokenStream> = vec![];
    let mut dummy_field_inits: Vec<proc_macro2::TokenStream> = vec![];
    let mut create_field_defs: Vec<proc_macro2::TokenStream> = vec![];
    let mut create_field_inits: Vec<proc_macro2::TokenStream> = vec![];
    let mut create_with_id_field_defs: Vec<proc_macro2::TokenStream> = vec![];
    let mut create_with_id_field_inits: Vec<proc_macro2::TokenStream> = vec![];
    let mut fk_field_names: Vec<String> = vec![];

    for (fk_field, fk_type_ident) in &foreign_keys {
        fk_field_names.push(fk_field.clone());

        let fk_fields = get_struct_fields_from_name(&fk_type_ident.to_string());

        for (field_name, field_type_str) in fk_fields {
            let method_name: Ident = format_ident!("where_{}_{}_eq", fk_field, field_name);
            let contains_method_name = format_ident!("where_{}_{}_contains", fk_field, field_name);
            let gte_method_name = format_ident!("where_{}_{}_gte", fk_field, field_name);
            let lte_method_name = format_ident!("where_{}_{}_lte", fk_field, field_name);
            let gt_method_name = format_ident!("where_{}_{}_gt", fk_field, field_name);
            let lt_method_name = format_ident!("where_{}_{}_lt", fk_field, field_name);
            let ty: syn::Type = syn::parse_str(&field_type_str.clone()).unwrap();

            match field_type_str.as_str() {
                "String" => {
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} = '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });

                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gte_method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} >= '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });

                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lte_method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} <= '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gt_method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} > '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lt_method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} < '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });

                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #contains_method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} CONTAINS '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });
                }
                "Option<String>" => {
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #method_name(mut self, val: Option<String>) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} = '{}'", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} = NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gte_method_name(mut self, val: Option<String>) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} >= '{}'", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} >= NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lte_method_name(mut self, val: Option<String>) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} <= '{}'", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} <= NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gt_method_name(mut self, val: Option<String>) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} > '{}'", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} > NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lt_method_name(mut self, val: Option<String>) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} < '{}'", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} < NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });

                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #contains_method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} CONTAINS '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });
                }
                "i8" | "i16" | "i32" | "i64" | "i128" | "u8" | "u16" | "u32" | "u64" | "u128"
                | "isize" | "usize" | "f32" | "f64" | "bool" | "Thing" => {
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{}.{} = {}", #fk_field, #field_name, val));
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gte_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{}.{} >= {}", #fk_field, #field_name, val));
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lte_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{}.{} <= {}", #fk_field, #field_name, val));
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gt_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{}.{} > {}", #fk_field, #field_name, val));
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lt_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{}.{} < {}", #fk_field, #field_name, val));
                            self
                        }
                    });
                }

                "Option<i8>" | "Option<i16>" | "Option<i32>" | "Option<i64>" | "Option<i128>"
                | "Option<isize>" | "Option<u8>" | "Option<u16>" | "Option<u32>"
                | "Option<u64>" | "Option<u128>" | "Option<usize>" | "Option<f32>"
                | "Option<f64>" | "Option<bool>" | "Option<Thing>" => {
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #method_name(mut self, val: #ty) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} = {}", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} = NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gte_method_name(mut self, val: #ty) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} >= {}", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} >= NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lte_method_name(mut self, val: #ty) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} <= {}", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} <= NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #gt_method_name(mut self, val: #ty) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} > {}", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} > NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #lt_method_name(mut self, val: #ty) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{}.{} < {}", #fk_field, #field_name, v));
                            } else {
                                self.filters.push(format!("{}.{} < NONE", #fk_field, #field_name));
                            }
                            self
                        }
                    });
                }
                _ => {
                    foreign_key_where_methods.push(quote! {
                        #[allow(dead_code)]
                        pub fn #method_name(mut self, val: String) -> Self {
                            self.filters.push(format!("{}.{} = '{}'", #fk_field, #field_name, val));
                            self
                        }
                    });
                }
            }
        }
    }

    for field in &fields {
        let field_ident = field.ident.as_ref().unwrap();
        let ty = &field.ty;

        let method_name = format_ident!("where_{}_eq", field_ident);
        let contains_method_name = format_ident!("where_{}_contains", field_ident);

        let gte_method_name = format_ident!("where_{}_gte", field_ident);
        let lte_method_name = format_ident!("where_{}_lte", field_ident);
        let gt_method_name = format_ident!("where_{}_gt", field_ident);
        let lt_method_name = format_ident!("where_{}_lt", field_ident);

        let (is_option, inner_ty) = match ty {
            Type::Path(p) if p.path.segments.len() == 1 && p.path.segments[0].ident == "Option" => {
                if let syn::PathArguments::AngleBracketed(args) = &p.path.segments[0].arguments {
                    if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                        (true, inner)
                    } else {
                        (true, ty)
                    }
                } else {
                    (true, ty)
                }
            }
            _ => (false, ty),
        };

        let (is_vec, vec_inner_ty) = match inner_ty {
            Type::Path(p) if p.path.segments.len() == 1 && p.path.segments[0].ident == "Vec" => {
                if let syn::PathArguments::AngleBracketed(args) = &p.path.segments[0].arguments {
                    if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                        (true, inner)
                    } else {
                        (true, inner_ty)
                    }
                } else {
                    (true, inner_ty)
                }
            }
            _ => (false, inner_ty),
        };

        let (is_foreign_key, target_ty_opt) = match vec_inner_ty {
            Type::Path(p) => {
                if p.path.segments.len() == 1 && p.path.segments[0].ident == "ForeignKey" {
                    if let syn::PathArguments::AngleBracketed(args) = &p.path.segments[0].arguments
                    {
                        if let Some(syn::GenericArgument::Type(Type::Path(tp))) = args.args.first()
                        {
                            let target = &tp.path.segments[0].ident;
                            (true, Some(target.clone()))
                        } else {
                            (true, None)
                        }
                    } else {
                        (true, None)
                    }
                } else {
                    (false, None)
                }
            }
            _ => (false, None),
        };

        if field_ident == "id" {
            where_methods.push(quote! {
                pub fn #method_name(mut self, val: surrealdb::sql::Thing) -> Self {
                    self.filters.push(format!("id = {}", val));
                    self
                }
            });

            dummy_field_inits.push(quote! {
                #field_ident: surrealdb::sql::Thing::from(("example", "123"))
            });
        } else if is_vec && is_foreign_key {
            if let Some(ref _target_ty) = target_ty_opt {
                let array_contains_method = format_ident!("where_{}_contains_fk", field_ident);
                where_methods.push(quote! {
                    #[allow(dead_code)]
                    pub fn #array_contains_method(mut self, val: surrealdb::sql::Thing) -> Self {
                        self.filters.push(format!("type::is::array({}) AND {}[WHERE id = {}:{}] != []",
                            stringify!(#field_ident), stringify!(#field_ident), val.tb, val.id.to_raw()));
                        self
                    }
                });

                let array_not_empty_method = format_ident!("where_{}_not_empty", field_ident);
                where_methods.push(quote! {
                    #[allow(dead_code)]
                    pub fn #array_not_empty_method(mut self) -> Self {
                        self.filters.push(format!("type::is::array({}) AND {} != []",
                            stringify!(#field_ident), stringify!(#field_ident)));
                        self
                    }
                });

                let array_empty_method = format_ident!("where_{}_empty", field_ident);
                where_methods.push(quote! {
                    #[allow(dead_code)]
                    pub fn #array_empty_method(mut self) -> Self {
                        self.filters.push(format!("(NOT type::is::array({}) OR {} = [])",
                            stringify!(#field_ident), stringify!(#field_ident)));
                        self
                    }
                });
            }
        } else if is_foreign_key {
            if is_option {
                where_methods.push(quote! {
                    pub fn #method_name(mut self, val: juli_orm_core::ForeignKey<#target_ty_opt>) -> Self {
                        self.filters.push(format!("{}.id = {}", stringify!(#field_ident), val.id()));
                        self
                    }
                });
            } else {
                where_methods.push(quote! {
                    pub fn #method_name(mut self, val: juli_orm_core::ForeignKey<#target_ty_opt>) -> Self {
                        self.filters.push(format!("{}.id = {}", stringify!(#field_ident), val.id()));
                        self
                    }
                });
            }
        } else if is_vec {
        } else {
            if is_option {
                if let Type::Path(tp) = inner_ty {
                    let type_name = tp.path.segments[0].ident.to_string();
                    match type_name.as_str() {
                        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32"
                        | "u64" | "u128" | "usize" | "f32" | "f64" | "bool" | "Thing" => {
                            where_methods.push(quote! {
                                pub fn #method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} = {}", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} = NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gte_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} >= {}", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} >= NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lte_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} <= {}", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} <= NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gt_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} > {}", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} > NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lt_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} < {}", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} < NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                        }
                        _ => {
                            where_methods.push(quote! {
                                pub fn #method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} = '{}'", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} = NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gte_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} >= '{}'", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} >= NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lte_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} <= '{}'", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} <= NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gt_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} > '{}'", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} > NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lt_method_name(mut self, val: #ty) -> Self {
                                    if let Some(v) = val {
                                        self.filters.push(format!("{} < '{}'", stringify!(#field_ident), v));
                                    } else {
                                        self.filters.push(format!("{} < NONE", stringify!(#field_ident)));
                                    }
                                    self
                                }
                            });
                        }
                    }
                } else {
                    where_methods.push(quote! {
                        pub fn #method_name(mut self, val: #ty) -> Self {
                            if let Some(v) = val {
                                self.filters.push(format!("{} = '{}'", stringify!(#field_ident), v));
                            } else {
                                self.filters.push(format!("{} = NONE", stringify!(#field_ident)));
                            }
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #gte_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} >= '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #lte_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} <= '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #gt_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} > '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #lt_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} < '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                }
            } else {
                if let Type::Path(tp) = inner_ty {
                    let type_name = tp.path.segments[0].ident.to_string();
                    match type_name.as_str() {
                        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" | "u8" | "u16" | "u32"
                        | "u64" | "u128" | "usize" | "f32" | "f64" | "bool" | "Thing" => {
                            where_methods.push(quote! {
                                pub fn #method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} = {}", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gte_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} >= {}", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lte_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} <= {}", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gt_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} > {}", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lt_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} < {}", stringify!(#field_ident), val));
                                    self
                                }
                            });
                        }
                        _ => {
                            where_methods.push(quote! {
                                pub fn #method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} = '{}'", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gte_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} >= '{}'", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lte_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} <= '{}'", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #gt_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} > '{}'", stringify!(#field_ident), val));
                                    self
                                }
                            });
                            where_methods.push(quote! {
                                pub fn #lt_method_name(mut self, val: #ty) -> Self {
                                    self.filters.push(format!("{} < '{}'", stringify!(#field_ident), val));
                                    self
                                }
                            });
                        }
                    }
                } else {
                    where_methods.push(quote! {
                        pub fn #method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} = '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #gte_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} >= '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #lte_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} <= '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #gt_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} > '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                    where_methods.push(quote! {
                        pub fn #lt_method_name(mut self, val: #ty) -> Self {
                            self.filters.push(format!("{} < '{}'", stringify!(#field_ident), val));
                            self
                        }
                    });
                }
            }

            if let Type::Path(tp) = inner_ty {
                let type_name = tp.path.segments[0].ident.to_string();
                if type_name == "String" {
                    if is_option {
                        where_methods.push(quote! {
                            pub fn #contains_method_name(mut self, val: String) -> Self {
                                self.filters.push(format!("{} CONTAINS '{}'", stringify!(#field_ident), val));
                                self
                            }
                        });
                    } else {
                        where_methods.push(quote! {
                            pub fn #contains_method_name(mut self, val: String) -> Self {
                                self.filters.push(format!("{} CONTAINS '{}'", stringify!(#field_ident), val));
                                self
                            }
                        });
                    }
                }
            }
        }

        if field_ident != "id" {
            create_field_defs.push(quote! {
                pub #field_ident: #ty
            });

            create_field_inits.push(quote! {
                #field_ident: create_data.#field_ident
            });
        }

        create_with_id_field_defs.push(quote! {
            pub #field_ident: #ty
        });

        if field_ident != "id" {
            create_with_id_field_inits.push(quote! {
                #field_ident: create_with_id_data.#field_ident
            });
        }

        if is_vec && is_foreign_key {
            if is_option {
                manager_field_defs.push(quote! {
                    pub #field_ident: Option<Vec<surrealdb::sql::Thing>>
                });
                struct_to_manager_conversions.push(quote! {
                    #field_ident: item.#field_ident.clone().map(|vec_fk| {
                        vec_fk.into_iter().map(|fk| fk.id()).collect()
                    })
                });
            } else {
                manager_field_defs.push(quote! {
                    pub #field_ident: Vec<surrealdb::sql::Thing>
                });
                struct_to_manager_conversions.push(quote! {
                    #field_ident: item.#field_ident.clone().into_iter().map(|fk| fk.id()).collect()
                });
            }
        } else if is_foreign_key {
            if is_option {
                manager_field_defs.push(quote! {
                    pub #field_ident: Option<surrealdb::sql::Thing>
                });
                struct_to_manager_conversions.push(quote! {
                    #field_ident: item.#field_ident.clone().map(|fk| fk.id())
                });
            } else {
                manager_field_defs.push(quote! {
                    pub #field_ident: surrealdb::sql::Thing
                });
                struct_to_manager_conversions.push(quote! {
                    #field_ident: item.#field_ident.clone().id()
                });
            }
        } else {
            if field_ident != "id" {
                manager_field_defs.push(quote! {
                    pub #field_ident: #ty
                });
                struct_to_manager_conversions.push(quote! {
                    #field_ident: item.#field_ident.clone()
                });
            }
        }

        let dummy_val = if field_ident == "id" {
            continue;
        } else if is_vec && is_foreign_key {
            let fk_info = foreign_keys
                .iter()
                .find(|(field, _)| field == &field_ident.to_string());
            if let Some((_, target_type)) = fk_info {
                let target_table = target_type.to_string().to_lowercase();
                if is_option {
                    quote! { Some(vec![juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from((#target_table, "123")))]) }
                } else {
                    quote! { vec![juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from((#target_table, "123")))] }
                }
            } else {
                if is_option {
                    quote! { Some(vec![juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from(("unknown", "123")))]) }
                } else {
                    quote! { vec![juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from(("unknown", "123")))] }
                }
            }
        } else if is_foreign_key {
            let fk_info = foreign_keys
                .iter()
                .find(|(field, _)| field == &field_ident.to_string());
            if let Some((_, target_type)) = fk_info {
                let target_table = target_type.to_string().to_lowercase();
                if is_option {
                    quote! { Some(juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from((#target_table, "123")))) }
                } else {
                    quote! { juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from((#target_table, "123"))) }
                }
            } else {
                if is_option {
                    quote! { Some(juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from(("unknown", "123")))) }
                } else {
                    quote! { juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from(("unknown", "123"))) }
                }
            }
        } else if is_vec {
            if is_option {
                quote! { Some(vec![]) }
            } else {
                quote! { vec![] }
            }
        } else if is_option {
            if let Type::Path(tp) = inner_ty {
                let type_name = tp.path.segments[0].ident.to_string();
                match type_name.as_str() {
                    "String" => quote! { Some(format!("example_{}", stringify!(#field_ident))) },
                    "i32" => quote! { Some(42) },
                    _ => quote! { None },
                }
            } else {
                quote! { None }
            }
        } else if let Type::Path(tp) = inner_ty {
            let type_name = tp.path.segments[0].ident.to_string();
            match type_name.as_str() {
                "String" => quote! { format!("example_{}", stringify!(#field_ident)) },
                "i32" => quote! { 42 },
                _ => quote! { Default::default() },
            }
        } else {
            quote! { Default::default() }
        };

        dummy_field_inits.push(quote! {
            #field_ident: #dummy_val
        });
    }

    let fetch_paths = collect_fetch_paths(&struct_name.to_string(), None);

    let mut all_fetch_paths = fetch_paths.clone();

    if struct_name.to_string() == "Episodes" {
        let user_fk_fields = vec!["translators", "proofreaders", "uploaders", "typesetters"];
        for fk_field in user_fk_fields {
            all_fetch_paths.push(format!("{}.roles", fk_field));
        }
    }

    let fetch_path_literals: Vec<proc_macro2::TokenStream> =
        all_fetch_paths.iter().map(|p| quote! { #p }).collect();
    let expanded = quote! {
        #input


        #[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
        pub struct #create_name {
            #(#create_field_defs),*
        }


        #[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
        pub struct #create_with_id_name {
            #(#create_with_id_field_defs),*
        }

        pub struct #builder_name {
            filters: Vec<String>,
            order_clauses: Vec<String>,
            select_clauses: Vec<String>,
            omit_clauses: Vec<String>,
            custom_fetch_paths: Vec<String>,
        }

        impl #builder_name {
            pub fn new() -> Self {
                Self {
                    filters: vec![],
                    order_clauses: vec![],
                    select_clauses: vec![],
                    omit_clauses: vec![],
                    custom_fetch_paths: vec![],
                }
            }

            #(#where_methods)*
            #(#foreign_key_where_methods)*

            pub fn order_by(mut self, field: &str, direction: &str) -> Self {
                let direction = match direction.to_lowercase().as_str() {
                    "desc" | "descending" => "DESC",
                    _ => "ASC",
                };
                self.order_clauses.push(format!("{} {}", field, direction));
                self
            }

            pub async fn fetch(&self) -> Result<Vec<#struct_name>, juli_orm_core::JuliError> {
                let db = juli_orm_core::get_db().await?;

                let fetch_paths: Vec<&str> = vec![#(#fetch_path_literals),*];
                let mut query_end = "".to_string();

                let mut select_clause = if self.select_clauses.is_empty() {
                    "SELECT *".to_string()
                } else {
                    format!("SELECT {}", self.select_clauses.join(", "))
                };

                let omit_clause = if self.omit_clauses.is_empty() {
                    format!(" FROM {}", #table_name)
                } else {
                    select_clause = "".to_string();
                    query_end = ")".to_string();

                    format!(
                        "SELECT * OMIT {} FROM (SELECT * FROM {}",
                        self.omit_clauses.join(", "),
                        #table_name
                    )
                };

                let fetch_clause = if fetch_paths.is_empty() && self.custom_fetch_paths.is_empty() {
                    "".to_string()
                } else if self.custom_fetch_paths.is_empty() {
                    let fetch_clauses: Vec<String> =
                        fetch_paths.iter().map(|fk| fk.to_string()).collect();

                    format!(" FETCH {}", fetch_clauses.join(", "))
                } else if fetch_paths.is_empty() {
                    let custom_fetch_clauses: Vec<String> =
                        self.custom_fetch_paths.iter().map(|fk| fk.to_string()).collect();

                    format!(" FETCH {}", custom_fetch_clauses.join(", "))
                } else {
                    let fetch_clauses: Vec<String> =
                        fetch_paths.iter().map(|fk| fk.to_string()).collect();

                    let custom_fetch_clauses: Vec<String> =
                        self.custom_fetch_paths.iter().map(|fk| fk.to_string()).collect();

                    format!(
                        " FETCH {}, {}",
                        fetch_clauses.join(", "),
                        custom_fetch_clauses.join(", ")
                    )
                };

                let where_clause = if self.filters.is_empty() {
                    "".to_string()
                } else {
                    format!(" WHERE {}", self.filters.join(" AND "))
                };

                let order_clause = if self.order_clauses.is_empty() {
                    "".to_string()
                } else {
                    format!(" ORDER BY {}", self.order_clauses.join(", "))
                };

                let query = format!(
                    "{}{}{}{}{}{}",
                    select_clause,
                    omit_clause,
                    where_clause,
                    order_clause,
                    fetch_clause,
                    query_end
                );

                #[cfg(debug_assertions)]
                println!("Executing query: {}", query);

                let result = db.query(&query).await?;

                let res: Vec<#struct_name> =
                    juli_orm_core::fix_query_result(result).await?;

                Ok(res)
            }

            pub fn select(mut self, selected_fields: Vec<&str>) -> Self {

                self.select_clauses.push(selected_fields.join(", "));
                self
            }

            pub fn omit(mut self, omit_fields: Vec<&str>) -> Self {

                self.omit_clauses.push(omit_fields.join(", "));
                self
            }

            pub async fn fields_to_fetch(mut self, fetch_fields: Vec<&str>) -> Self {
                self.custom_fetch_paths.push(fetch_fields.join(", "));
                self
            }



            pub async fn fetch_to_value(&self) -> Result<Vec<serde_json::Value>, juli_orm_core::JuliError> {
                let db = juli_orm_core::get_db().await?;


                let fetch_paths: Vec<&str> = vec![#(#fetch_path_literals),*];
                let mut query_end = "".to_string();

                let mut select_clause = if self.select_clauses.is_empty() {
                    format!("SELECT *")
                } else {
                    format!("SELECT {}", self.select_clauses.join(", "))
                };
                let omit_clause = if self.omit_clauses.is_empty() {
                    format!(" FROM {}", #table_name)
                } else {
                    select_clause = "".to_string();
                    query_end = ")".to_string();
                    format!("SELECT * OMIT {} FROM (SELECT * FROM {}", self.omit_clauses.join(", "), #table_name)
                };

                let fetch_clause = if fetch_paths.is_empty() && self.custom_fetch_paths.is_empty() {
                    "".to_string()
                } else {
                    if self.custom_fetch_paths.is_empty() {
                        let fetch_clauses: Vec<String> = fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        format!(" FETCH {}", fetch_clauses.join(", "))
                    } else if fetch_paths.is_empty() {
                        let fetch_clauses: Vec<String> = self.custom_fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        format!(" FETCH {}", fetch_clauses.join(", "))
                    } else {
                        let fetch_clauses: Vec<String> = fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        let custom_fetch_clauses: Vec<String> = self.custom_fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        format!(" FETCH {}, {}", fetch_clauses.join(", "), custom_fetch_clauses.join(", "))
                    }
                };


                let where_clause = if self.filters.is_empty() {
                    "".to_string()
                } else {
                    format!(" WHERE {}", self.filters.join(" AND "))
                };

                let order_clause = if self.order_clauses.is_empty() {
                    "".to_string()
                } else {
                    format!(" ORDER BY {}", self.order_clauses.join(", "))
                };

                let query = format!("{}{}{}{}{}{}", select_clause, omit_clause, where_clause, order_clause, fetch_clause, query_end);


                #[cfg(debug_assertions)]
                println!("Executing query: {}", query);
                let mut result = db.query(&query).await?;

                let res: Vec<serde_json::Value> = juli_orm_core::fix_query_result(result).await?;
                Ok(res)
            }

            pub async fn fetch_to_own_struct<T>(&self) -> Result<Vec<T>, juli_orm_core::JuliError>
            where
                T: serde::de::DeserializeOwned,
            {
                let db = juli_orm_core::get_db().await?;


                let fetch_paths: Vec<&str> = vec![#(#fetch_path_literals),*];

                let mut query_end = "".to_string();
                let mut select_clause = if self.select_clauses.is_empty() {
                    format!("SELECT *")
                } else {
                    format!("SELECT {}", self.select_clauses.join(", "))
                };
                let omit_clause = if self.omit_clauses.is_empty() {
                    format!(" FROM {}", #table_name)
                } else {
                    select_clause = "".to_string();
                    query_end = ")".to_string();
                    format!("SELECT * OMIT {} FROM (SELECT * FROM {}", self.omit_clauses.join(", "), #table_name)
                };
                let fetch_clause = if fetch_paths.is_empty() && self.custom_fetch_paths.is_empty() {
                    "".to_string()
                } else {
                    if self.custom_fetch_paths.is_empty() {
                        let fetch_clauses: Vec<String> = fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        format!(" FETCH {}", fetch_clauses.join(", "))
                    } else if fetch_paths.is_empty() {
                        let fetch_clauses: Vec<String> = self.custom_fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        format!(" FETCH {}", fetch_clauses.join(", "))
                    } else {
                        let fetch_clauses: Vec<String> = fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        let custom_fetch_clauses: Vec<String> = self.custom_fetch_paths.iter().map(|fk| fk.to_string()).collect();
                        format!(" FETCH {}, {}", fetch_clauses.join(", "), custom_fetch_clauses.join(", "))
                    }
                };

                let where_clause = if self.filters.is_empty() {
                    "".to_string()
                } else {
                    format!(" WHERE {}", self.filters.join(" AND "))
                };

                let order_clause = if self.order_clauses.is_empty() {
                    "".to_string()
                } else {
                    format!(" ORDER BY {}", self.order_clauses.join(", "))
                };

                let query = format!("{}{}{}{}{}{}", select_clause, omit_clause, where_clause, order_clause, fetch_clause, query_end);

                #[cfg(debug_assertions)]
                println!("Executing query: {}", query);
                let mut result = db.query(&query).await?;

                let res: Vec<T> = juli_orm_core::fix_query_result(result).await?;
                Ok(res)
            }


            pub async fn first(&self) -> Result<Option<#struct_name>, juli_orm_core::JuliError> {
                let mut results = self.fetch().await?;
                Ok(results.pop())
            }
        }


        #[derive(serde::Serialize, serde::Deserialize, Clone, Debug)]
        pub struct #manager_struct_name {
            #(#manager_field_defs),*
        }

        impl From<#struct_name> for #manager_struct_name {
            fn from(item: #struct_name) -> Self {
                Self {
                    #(#struct_to_manager_conversions),*
                }
            }
        }

        pub struct #manager_name;

        impl #manager_name {
            pub async fn create(&self, create_data: #create_name) -> Result<#struct_name, juli_orm_core::JuliError> {
                let db = juli_orm_core::get_db().await?;

                let temp_data = #struct_name {
                    id: surrealdb::sql::Thing::from((#table_name, juli_orm_core::new_id().await.as_str())),
                    #(#create_field_inits),*
                };
                let manager_data: #manager_struct_name = temp_data.clone().into();
                match db.query(format!("CREATE {} CONTENT $data RETURN id", #table_name))
                .bind(("data", manager_data))
                .await
            {
                Ok(mut result) => {
                    let id = juli_orm_core::extract_id_from_query_result(format!("{:?}", result)).await?;

                    self.find_by_id(id).await?.ok_or(juli_orm_core::JuliError::CreateFailed)
                }
                Err(e) => {
                    eprintln!("Query failed: {:?}", e);
                    self.find_by_id(temp_data.id.id.to_raw()).await?.ok_or(juli_orm_core::JuliError::CreateFailed)
                }
            }

            }

            pub async fn create_with_id(&self, create_with_id_data: #create_with_id_name) -> Result<#struct_name, juli_orm_core::JuliError> {
                let db = juli_orm_core::get_db().await?;

                let temp_data = #struct_name {
                    id: create_with_id_data.id,
                    #(#create_with_id_field_inits),*
                };
                let manager_data: #manager_struct_name = temp_data.clone().into();
                match db.query(format!("CREATE {} CONTENT $data RETURN id", #table_name))
                .bind(("data", manager_data))
                .await
            {
                Ok(mut result) => {

                    let id = juli_orm_core::extract_id_from_query_result(format!("{:?}", result)).await?;

                    self.find_by_id(id).await?.ok_or(juli_orm_core::JuliError::CreateFailed)
                }
                Err(e) => {
                    eprintln!("Query failed: {:?}", e);
                    self.find_by_id(temp_data.id.id.to_raw()).await?.ok_or(juli_orm_core::JuliError::CreateFailed)
                }
            }
            }



            pub async fn merge_force<T>(&self, id: String, data: T) -> Result<#struct_name, juli_orm_core::JuliError>
            where
                T: serde::Serialize + 'static,
            {
                let db = juli_orm_core::get_db().await?;
                match db.query(format!("UPDATE {}:{} MERGE $data RETURN id", #table_name, id))
                .bind(("data", data))
                .await
                {
                    Ok(mut result) => {
                        let id = juli_orm_core::extract_id_from_query_result(format!("{:?}", result)).await?;
                        self.find_by_id(id).await?.ok_or(juli_orm_core::JuliError::UpdateFailed)
                    }
                    Err(e) => {
                        eprintln!("Query failed: {:?}", e);
                        self.find_by_id(id).await?.ok_or(juli_orm_core::JuliError::UpdateFailed)
                    }
                }
            }


            pub async fn merge<T>(&self, id: String, data: T) -> Result<#struct_name, juli_orm_core::JuliError>
            where
                T: serde::Serialize + 'static,
            {
                let db = juli_orm_core::get_db().await?;


                let converted_data = juli_orm_core::serialize_with_things(&data);

                match db.query(format!("UPDATE {}:{} MERGE $data RETURN id", #table_name, id))
                .bind(("data", converted_data))
                .await
                {
                    Ok(mut result) => {
                        let id = juli_orm_core::extract_id_from_query_result(format!("{:?}", result)).await?;
                        self.find_by_id(id).await?.ok_or(juli_orm_core::JuliError::UpdateFailed)
                    }
                    Err(e) => {
                        eprintln!("Query failed: {:?}", e);
                        self.find_by_id(id).await?.ok_or(juli_orm_core::JuliError::UpdateFailed)
                    }
                }
            }




            pub async fn update(&self, id: surrealdb::sql::Thing, data: #struct_name) -> Result<#struct_name, juli_orm_core::JuliError> {
                let db = juli_orm_core::get_db().await?;



                match db.query(format!("UPDATE {}:{} MERGE $data", #table_name, id.id.to_raw()))
                .bind(("data", data))
                .await
                {
                    Ok(mut result) => {
                        let id = juli_orm_core::extract_id_from_query_result(format!("{:?}", result)).await?;
                        self.find_by_id(id).await?.ok_or(juli_orm_core::JuliError::UpdateFailed)
                    }
                    Err(e) => {
                        eprintln!("Query failed: {:?}", e);
                        self.find_by_id(id.id.to_raw()).await?.ok_or(juli_orm_core::JuliError::UpdateFailed)
                    }
                }


            }

            pub async fn delete(&self, id: String) -> Result<(), juli_orm_core::JuliError> {
                let db = juli_orm_core::get_db().await?;
                let _: Option<#struct_name> = db.delete((#table_name, id)).await?;
                Ok(())
            }

            pub async fn find_by_id(&self, id: String) -> Result<Option<#struct_name>, juli_orm_core::JuliError> {
                let db = juli_orm_core::get_db().await?;


                let fetch_paths: Vec<&str> = vec![#(#fetch_path_literals),*];

                if fetch_paths.is_empty() {
                    let result: Option<#struct_name> = db.select((#table_name, id.as_str())).await?;
                    Ok(result)
                } else {


                    let fetch_clauses: Vec<String> = fetch_paths.iter().map(|fk| fk.to_string()).collect();
                    let fetch_clause = if fetch_clauses.is_empty() {
                        "".to_string()
                    } else {
                        format!(" FETCH {}", fetch_clauses.join(", "))
                    };

                    let query = format!("SELECT * FROM {} WHERE id = {}:{}{}", #table_name, #table_name, id, fetch_clause);



                    let result = db.query(&query).await?;
                    let res: Vec<#struct_name> = juli_orm_core::fix_query_result(result).await?;

                    Ok(res.into_iter().next())
                }
            }
        }

        impl #struct_name {
            pub fn query() -> #builder_name {
                #builder_name::new()
            }

            pub fn manage() -> #manager_name {
                #manager_name
            }

            pub async fn create(create_data: #create_name) -> Result<#struct_name, juli_orm_core::JuliError> {
                Self::manage().create(create_data).await
            }

            pub async fn create_with_id(create_with_id_data: #create_with_id_name) -> Result<#struct_name, juli_orm_core::JuliError> {
                Self::manage().create_with_id(create_with_id_data).await
            }

            pub async fn update(id: surrealdb::sql::Thing, data: #struct_name) -> Result<#struct_name, juli_orm_core::JuliError> {
                Self::manage().update(id, data).await
            }

            pub async fn delete(id: String) -> Result<(), juli_orm_core::JuliError> {
                Self::manage().delete(id).await
            }

            pub async fn find_by_id(id: String) -> Result<Option<#struct_name>, juli_orm_core::JuliError> {
                Self::manage().find_by_id(id).await
            }
        }
    };

    TokenStream::from(expanded)
}
