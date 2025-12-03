use chrono::Utc;
use once_cell::sync::Lazy;
use serde::de::Error;
use serde::{Deserialize, Serialize};
use serde_json;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::time::Duration;
use surrealdb::engine::remote::ws::{Client, Ws};
use surrealdb::opt::auth::Root;
use surrealdb::{
    Surreal,
    sql::{Object, Thing, Value},
};
use uuid::{NoContext, Timestamp, Uuid};

static DB: OnceLock<Surreal<Client>> = OnceLock::new();


static STRUCT_FIELDS: Lazy<Mutex<HashMap<String, Vec<(String, String)>>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));


#[derive(Debug, Clone)]
pub struct DatabaseConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub namespace: String,
    pub database: String,
}

impl Default for DatabaseConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".to_string(),
            port: 3246,
            username: "root".to_string(),
            password: "root".to_string(),
            namespace: "app".to_string(),
            database: "ormtest".to_string(),
        }
    }
}


#[derive(Debug, Clone)]
pub struct ForeignFields {
    pub model: String,
    pub foreign_key_fields: Vec<(String, String)>, 
}


pub fn register_fields(model: String, fields: Vec<(String, String)>) {
    if let Ok(mut registry) = STRUCT_FIELDS.lock() {
        
        registry.insert(model, fields);
        
        
    }
}


pub fn get_struct_fields_from_name(type_name: &str) -> Vec<(String, String)> {
    
    if let Ok(registry) = STRUCT_FIELDS.lock() {
        if let Some(fields) = registry.get(type_name) {
            
            return fields.clone();
        }
    }

    
    
    
    vec![]
}

use serde_json::Map;
use serde_json::{Value as JsonValue, json};
use surrealdb::sql::Id;


pub fn serialize_with_things<T>(data: &T) -> surrealdb::sql::Value
where
    T: serde::Serialize,
{
    let json_value = serde_json::to_value(data).unwrap_or_default();

    let converted_value =
        surrealdb::sql::to_value(json_value).expect("Failed to convert to surrealdb::sql::Value");
    let converted = convert_foreign_keys_to_real_things(converted_value);
    
    converted
}

pub fn convert_foreign_keys_to_real_things(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut new_map = Object::default();

            for (key, val) in map.into_iter() {
                if key == "id" {
                    continue;
                }

                match &val {
                    Value::Object(inner) => {
                        if let Some(Value::Object(id_obj)) = inner.get("id") {
                            if let (Some(Value::Strand(tb)), Some(Value::Object(nested_id))) =
                                (id_obj.get("tb"), id_obj.get("id"))
                            {
                                if let Some(Value::Strand(id_str)) = nested_id.get("String") {
                                    let thing = Thing::from((tb.0.clone(), id_str.0.clone()));
                                    new_map.insert(key, Value::Thing(thing));
                                    continue;
                                }
                            }
                        }

                        new_map.insert(key, convert_foreign_keys_to_real_things(val));
                    }

                    Value::Array(_) => {
                        new_map.insert(key, convert_foreign_keys_to_real_things(val));
                    }

                    _ => {
                        new_map.insert(key, val);
                    }
                }
            }

            Value::Object(new_map)
        }

        Value::Array(arr) => Value::Array(
            arr.into_iter()
                .map(|item| match &item {
                    Value::Object(inner) => {
                        if let Some(Value::Object(id_obj)) = inner.get("id") {
                            if let (Some(Value::Strand(tb)), Some(Value::Object(nested_id))) =
                                (id_obj.get("tb"), id_obj.get("id"))
                            {
                                if let Some(Value::Strand(id_str)) = nested_id.get("String") {
                                    let thing = Thing::from((tb.0.clone(), id_str.0.clone()));
                                    return Value::Thing(thing);
                                }
                            }
                        }

                        convert_foreign_keys_to_real_things(item)
                    }

                    _ => convert_foreign_keys_to_real_things(item),
                })
                .collect(),
        ),

        _ => value,
    }
}

pub fn thing_to_json_object(thing: &Thing) -> JsonValue {
    let mut obj = Map::new();

    
    obj.insert("tb".to_string(), JsonValue::String(thing.tb.clone()));

    
    let id_json = match &thing.id {
        Id::String(s) => json!({ "String": s }),
        Id::Number(n) => json!({ "Number": n }),
        Id::Uuid(u) => json!({ "Uuid": u }),

        &_ => JsonValue::Null,
        
    };

    obj.insert("id".to_string(), id_json);

    JsonValue::Object(obj)
}

pub async fn fix_query_result<T>(mut response: surrealdb::Response) -> Result<T, JuliError>
where
    T: serde::de::DeserializeOwned,
{
    
    let raw_value: surrealdb::Value = response.take(0).unwrap();

    let raw_value_string: String = raw_value.to_string();

    let parsed_value = surrealdb::sql::value(raw_value_string.as_str());

    match parsed_value {
        Ok(value) => {
            
            let temp_value = into_serde_value(value);

            
            let typed_result = serde_json::from_value(temp_value)?;

            Ok(typed_result)
        }
        Err(e) => {
            println!("Error: {:?}", e);
            
            Err(JuliError::JsonError(serde_json::Error::custom(format!(
                "Parse error: {e:?}"
            ))))
            
            
            
        }
    }
}

pub fn into_serde_value(value: surrealdb::sql::Value) -> serde_json::Value {
    match value {
        
        
        
        surrealdb::sql::Value::None | surrealdb::sql::Value::Null => JsonValue::Null,
        surrealdb::sql::Value::Bool(boolean) => boolean.into(),
        surrealdb::sql::Value::Number(number) => match number {
            surrealdb::sql::Number::Int(int) => int.into(),
            surrealdb::sql::Number::Float(float) => float.into(),
            surrealdb::sql::Number::Decimal(decimal) => json!(decimal),
            _ => unreachable!(),
        },
        surrealdb::sql::Value::Strand(strand) => strand.0.into(),
        surrealdb::sql::Value::Duration(duration) => duration.to_raw().into(),
        surrealdb::sql::Value::Datetime(datetime) => json!(datetime.0),
        surrealdb::sql::Value::Uuid(uuid) => json!(uuid.0),
        surrealdb::sql::Value::Array(array) => JsonValue::Array(
            surrealdb::sql::Array::from(array)
                .0
                .into_iter()
                .map(into_serde_value)
                .collect(),
        ),
        surrealdb::sql::Value::Object(object) => JsonValue::Object(
            surrealdb::sql::Object::from(object)
                .0
                .into_iter()
                .map(|(k, v)| (k, into_serde_value(v)))
                .collect(),
        ),
        surrealdb::sql::Value::Geometry(geo) => {
            json!(surrealdb::sql::Geometry::from(geo).to_string())
        }
        surrealdb::sql::Value::Bytes(bytes) => json!(bytes.into_inner()),

        
        
        surrealdb::sql::Value::Thing(thing) => thing_to_json_object(&thing),

        
        
        
        surrealdb::sql::Value::Param(param) => json!(param),
        surrealdb::sql::Value::Idiom(idiom) => json!(idiom),
        surrealdb::sql::Value::Table(table) => json!(table),
        surrealdb::sql::Value::Mock(mock) => json!(mock),
        surrealdb::sql::Value::Regex(regex) => json!(regex),
        surrealdb::sql::Value::Block(block) => json!(block),
        surrealdb::sql::Value::Range(range) => json!(range),
        surrealdb::sql::Value::Edges(edges) => json!(edges),
        surrealdb::sql::Value::Future(future) => json!(future),
        
        
        
        
        surrealdb::sql::Value::Constant(_constant) => {
            unimplemented!("Please spare me the suffering {:?}", _constant)
        }
        surrealdb::sql::Value::Cast(cast) => json!(cast),
        surrealdb::sql::Value::Function(function) => json!(function),
        surrealdb::sql::Value::Model(model) => json!(model),
        surrealdb::sql::Value::Query(query) => json!(query),
        surrealdb::sql::Value::Subquery(subquery) => json!(subquery),
        surrealdb::sql::Value::Expression(expression) => json!(expression),
        surrealdb::sql::Value::Closure(closure) => json!(closure),
        surrealdb::sql::Value::Refs(_) => json!(surrealdb::sql::Array::new()),
        _ => unreachable!(),
    }
}

#[derive(Debug)]
pub enum JuliError {
    JsonError(serde_json::Error),
    DatabaseError(surrealdb::Error),
    CustomError(String),
    QueryFailed,
    ConnectionFailed,
    CreateFailed,
    UpdateFailed,
    DeleteFailed,
}

impl From<surrealdb::Error> for JuliError {
    fn from(err: surrealdb::Error) -> Self {
        JuliError::DatabaseError(err)
    }
}

impl From<serde_json::Error> for JuliError {
    fn from(err: serde_json::Error) -> Self {
        JuliError::JsonError(err)
    }
}

impl std::fmt::Display for JuliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            JuliError::DatabaseError(e) => write!(f, "Database error: {}", e),
            JuliError::JsonError(e) => write!(f, "JSON error: {}", e),
            JuliError::CustomError(msg) => write!(f, "Custom error: {}", msg),
            JuliError::ConnectionFailed => write!(f, "Connection failed"),
            JuliError::QueryFailed => write!(f, "Query failed"),
            JuliError::CreateFailed => write!(f, "Create failed"),
            JuliError::UpdateFailed => write!(f, "Update failed"),
            JuliError::DeleteFailed => write!(f, "Delete failed"),
        }
    }
}

pub async fn initialize_db() -> Result<(), JuliError> {
    initialize_db_with_config(DatabaseConfig::default()).await
}

pub async fn initialize_db_with_config(config: DatabaseConfig) -> Result<(), JuliError> {
    let connection_string = format!("{}:{}", config.host, config.port);

    loop {
        println!("Starting database connection to {}...", connection_string);
        match Surreal::new::<Ws>(&connection_string).await {
            Ok(db) => {
                println!(
                    "Logging in to database with username: {}...",
                    config.username
                );
                if db
                    .signin(Root {
                        username: &config.username,
                        password: &config.password,
                    })
                    .await
                    .is_ok()
                {
                    println!(
                        "Using namespace: {} and database: {}...",
                        config.namespace, config.database
                    );
                    if db
                        .use_ns(&config.namespace)
                        .use_db(&config.database)
                        .await
                        .is_ok()
                    {
                        println!("Database initialized successfully");

                        
                        
                        
                        
                        
                        

                        DB.set(db).map_err(|_| JuliError::ConnectionFailed)?;
                        return Ok(());
                    }
                }
            }
            Err(e) => {
                println!(
                    "Database connection failed: {:?}. Retrying in 5 seconds...",
                    e
                );
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

pub async fn get_db() -> Result<&'static Surreal<Client>, JuliError> {
    if let Some(db) = DB.get() {
        Ok(db)
    } else {
        initialize_db().await?;
        DB.get().ok_or(JuliError::ConnectionFailed)
    }
}

pub async fn new_id() -> String {
    let now = Utc::now();
    let seconds = now.timestamp() as u64;
    let subsec_nanos = now.timestamp_subsec_nanos();
    let context = NoContext;
    let timestamp = Timestamp::from_unix(context, seconds, subsec_nanos);
    let uuid_v7 = Uuid::new_v7(timestamp);
    uuid_v7.to_string().replace("-", "")
}

use regex::Regex;
pub async fn extract_id_from_query_result(result: String) -> Result<String, JuliError> {
    let regex = Regex::new(r#"id: String\(\s*"([a-zA-Z0-9]+)"#).unwrap();
    let captures = regex.captures(&result).unwrap();
    let id = captures.get(1).unwrap().as_str().to_string();
    Ok(id)
}

#[derive(Clone)]
pub struct ForeignKey<T> {
    pub id: Thing,
    pub data: Option<T>,
}

impl<T> ForeignKey<T> {
    pub fn new(id: Thing) -> Self {
        Self { id, data: None }
    }

    pub fn with_data(data: T) -> Self
    where
        T: serde::Serialize,
    {
        let id = if let Ok(json) = serde_json::to_value(&data) {
            if let Some(id_val) = json.get("id") {
                if let Ok(record_id) = serde_json::from_value::<Thing>(id_val.clone()) {
                    record_id
                } else {
                    Thing::from(("unknown", "unknown"))
                }
            } else {
                Thing::from(("unknown", "unknown"))
            }
        } else {
            Thing::from(("unknown", "unknown"))
        };

        Self {
            id,
            data: Some(data),
        }
    }

    pub fn id(&self) -> Thing {
        self.id.clone()
    }

    pub fn data(&self) -> Option<&T> {
        self.data.as_ref()
    }

    pub fn into_data(self) -> Option<T>
    where
        T: Clone,
    {
        self.data
    }

    pub fn is_loaded(&self) -> bool {
        self.data.is_some()
    }

    pub async fn load(&self) -> Result<Option<T>, JuliError>
    where
        T: for<'de> Deserialize<'de> + Clone,
    {
        if let Some(data) = &self.data {
            Ok(Some((*data).clone()))
        } else {
            let db = get_db().await?;
            let record_id = self.id.to_string();
            let r = db.select(record_id).await?;
            let result = r.into_iter().next();
            Ok(result)
        }
    }
}

impl<T> std::fmt::Debug for ForeignKey<T>
where
    T: std::fmt::Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if let Some(data) = &self.data {
            write!(f, "ForeignKey(loaded: {:?}, id: {:?})", data, self.id)
        } else {
            write!(f, "ForeignKey(reference: {:?})", self.id)
        }
    }
}

impl<T> PartialEq for ForeignKey<T>
where
    T: PartialEq,
{
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.data == other.data
    }
}

impl<T> std::fmt::Display for ForeignKey<T>
where
    T: std::fmt::Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        if let Some(data) = &self.data {
            write!(f, "ForeignKey(loaded: {:?}, id: {:?})", data, self.id)
        } else {
            write!(f, "ForeignKey(reference: {:?})", self.id)
        }
    }
}

impl<T> Serialize for ForeignKey<T>
where
    T: Serialize,
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        if let Some(data) = &self.data {
            
            let mut map = serde_json::Map::new();
            
            map.insert(
                "id".to_string(),
                serde_json::to_value(&self.id).map_err(serde::ser::Error::custom)?,
            );
            
            let data_value = serde_json::to_value(data).map_err(serde::ser::Error::custom)?;
            if let serde_json::Value::Object(data_map) = data_value {
                for (k, v) in data_map {
                    map.insert(k, v);
                }
            }
            serde_json::Value::Object(map).serialize(serializer)
        } else {
            
            let mut map = serde_json::Map::new();
            map.insert(
                "id".to_string(),
                serde_json::to_value(&self.id).map_err(serde::ser::Error::custom)?,
            );
            serde_json::Value::Object(map).serialize(serializer)
        }
    }
}

impl<'de, T> Deserialize<'de> for ForeignKey<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{self, MapAccess, Visitor};
        use std::fmt;

        struct ForeignKeyVisitor<T> {
            _phantom: std::marker::PhantomData<T>,
        }

        impl<'de, T> Visitor<'de> for ForeignKeyVisitor<T>
        where
            T: Deserialize<'de>,
        {
            type Value = ForeignKey<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a ForeignKey object with id field")
            }

            fn visit_none<E>(self) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                let default_id = Thing::from(("unknown", "00000000-0000-0000-0000-000000000000"));
                Ok(ForeignKey {
                    id: default_id,
                    data: None,
                })
            }

            fn visit_unit<E>(self) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                self.visit_none()
            }

            fn visit_map<V>(self, mut map: V) -> Result<Self::Value, V::Error>
            where
                V: MapAccess<'de>,
            {
                let mut id: Option<Thing> = None;
                let mut data_fields: serde_json::Map<String, serde_json::Value> =
                    serde_json::Map::new();

                while let Some(key) = map.next_key::<String>()? {
                    if key == "id" {
                        id = Some(map.next_value()?);
                    } else {
                        let value: serde_json::Value = map.next_value()?;
                        data_fields.insert(key, value);
                    }
                }

                
                let id = match id {
                    Some(id) => id,
                    None => {
                        return Ok(ForeignKey {
                            id: Thing::from(("unknown", "00000000-0000-0000-0000-000000000000")),
                            data: None,
                        });
                    }
                };

                
                let data = if !data_fields.is_empty() {
                    let mut full_map = serde_json::Map::new();
                    full_map.insert(
                        "id".to_string(),
                        serde_json::to_value(&id).map_err(de::Error::custom)?,
                    );
                    for (k, v) in data_fields {
                        full_map.insert(k, v);
                    }
                    let data_value = serde_json::Value::Object(full_map);
                    Some(T::deserialize(data_value).map_err(de::Error::custom)?)
                } else {
                    None
                };

                Ok(ForeignKey { id, data })
            }
        }

        deserializer.deserialize_any(ForeignKeyVisitor::<T> {
            _phantom: std::marker::PhantomData,
        })
    }
}
