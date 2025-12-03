> [!WARNING]
> Juli might not be production-ready yet, but if you’ve been looking for a library like this, I’d love to hear your feedback.  
> A star on the repo would also mean a lot! The project will be maintained.  
> Next up on the roadmap is likely support for more database types.

# Juli ORM 

A powerful, type-safe ORM for SurrealDB built in Rust.

## Features

- ** Foreign Key Support** - Seamless handling of relationships with automatic data loading
- ** Type-Safe Queries** - Compile-time type checking for all query methods
- ** Smart Query Generation** - Automatically generates appropriate query methods based on field types
- ** Vec<ForeignKey> Support** - Full support for one-to-many and many-to-many relationships

## Quick Start

### 1. Add Dependencies

```toml
[dependencies]
juli_orm = { git = "https://github.com/yuukinoe/juli" }
juli_orm_core = { git = "https://github.com/yuukinoe/juli" }
```

### 2. Define Your Models

```rust
use juli_orm::{juli_model, juli_register_fields};
use juli_orm_core::ForeignKey;
use surrealdb::sql::Thing;

#[derive(Debug, Serialize, Deserialize, Clone)]
#[juli_register_fields]  // ← Registers fields automatically
#[juli_model()]
pub struct Article {
    pub id: Thing,
    pub title: String,
    pub content: String,
    pub author: Option<String>,
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[juli_register_fields]
#[juli_model()]
pub struct User {
    pub id: Thing,
    pub name: String,
    pub email: String,
    pub age: i32,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
#[juli_model(
    table = "comment",
    foreign_keys(article = "Article", user = "User")
)]
pub struct Comment {
    pub id: Thing,
    pub text: String,
    pub article: Option<ForeignKey<Article>>,
    pub user: Option<ForeignKey<User>>,
    pub replies: Option<Vec<ForeignKey<Comment>>>,
}
```

### 3. Use the ORM

```rust
// Create records
let article = Article::create(CreateArticle {
    title: "My First Post".to_string(),
    content: "Hello, World!".to_string(),
    author: Some("John Doe".to_string()),
    tags: Some(vec!["rust".to_string(), "orm".to_string()]),
}).await?;

// Query with automatic foreign key loading
let comments = Comment::query()
    .where_article_title_contains("Post")
    .where_user_name_eq("John Doe")
    .fetch()
    .await?;

// Vec<ForeignKey> queries
let comments_with_replies = Comment::query()
    .where_replies_not_empty()
    .fetch()
    .await?;

// Find by ID with full relations
let comment = Comment::find_by_id(comment_id).await?;
```

## Dynamic Field Discovery

Juli ORM automatically discovers your struct fields and generates appropriate query methods:

```rust
// Automatically generated based on Article fields:
Article::query()
    .where_title_contains("Rust")           // String field
    .where_author_eq(Some("John".to_string())) // Option<String> field
    .fetch()
    .await?;

// Automatically generated based on User fields:
User::query()
    .where_name_contains("John")            // String field
    .where_age_eq(25)                       // i32 field
    .fetch()
    .await?;
```

## Foreign Key Relationships

### Single Foreign Keys

```rust
// Automatically loads full Article data
let comments = Comment::query()
    .where_article_title_contains("Rust")
    .where_article_author_eq(Some("John".to_string()))
    .fetch()
    .await?;

// Each comment.article contains the full Article struct
for comment in comments {
    println!("Comment on: {}", comment.article.unwrap().title);
}
```

### Vec<ForeignKey> (One-to-Many/Many-to-Many)

```rust
// Find comments that have replies
let comments_with_replies = Comment::query()
    .where_replies_not_empty()
    .fetch()
    .await?;

// Find comments with no replies
let comments_without_replies = Comment::query()
    .where_replies_empty()
    .fetch()
    .await?;

// Find comments containing a specific reply
let specific_reply_id = Thing::from(("comment", "abc123"));
let fk = ForeignKey::new(specific_reply_id);
let comments = Comment::query()
    .where_replies_contains_fk(fk)
    .fetch()
    .await?;
```

## Type-Safe Query Methods

Juli ORM generates type-appropriate methods for each field:

| Field Type | Generated Methods |
|------------|-------------------|
| `String` | `.where_field_eq(val: String)`<br>`.where_field_contains(val: String)` |
| `Option<String>` | `.where_field_eq(val: Option<String>)`<br>`.where_field_contains(val: String)` |
| `i32` | `.where_field_eq(val: i32)` |
| `Option<i32>` | `.where_field_eq(val: Option<i32>)` |
| `Vec<ForeignKey<T>>` | `.where_field_contains_fk(fk)`<br>`.where_field_not_empty()`<br>`.where_field_empty()` |

## Architecture

### Field Registration System

```rust
// Global registry using once_cell
static STRUCT_FIELDS: Lazy<Mutex<HashMap<String, Vec<(String, String)>>>> = 
    Lazy::new(|| Mutex::new(HashMap::new()));

// Automatic field discovery
#[juli_register_fields]
#[juli_model()]
pub struct MyStruct {
    pub field1: String,        // → ("field1", "String")
    pub field2: Option<i32>,   // → ("field2", "Option<i32>")
}
```

### Query Builder

```rust
// Automatically generated query builder
pub struct CommentQuery {
    filters: Vec<String>,
    excluded_fields: Vec<String>,
}

impl CommentQuery {
    // Automatically generated methods based on discovered fields
    pub fn where_article_title_contains(mut self, val: String) -> Self { ... }
    pub fn where_user_age_eq(mut self, val: i32) -> Self { ... }
    pub fn exclude_text(mut self) -> Self { ... }
}
```

## Database Integration

Juli ORM is built for SurrealDB and generates optimized queries:

```sql
-- Automatic foreign key loading
SELECT * FROM comment 
WHERE article.title CONTAINS 'Rust' 
FETCH article, user;

-- Vec<ForeignKey> queries
SELECT * FROM comment 
WHERE type::is::array(replies) AND replies[WHERE id = comment:abc123] != [];

-- Field exclusion
SELECT id, title, author FROM article 
WHERE title CONTAINS 'Rust';
```

## Advanced Usage

### Field Exclusion

```rust
// Exclude sensitive fields from results
let articles = Article::query()
    .exclude_content()  // Won't include content in SELECT
    .exclude_author()   // Won't include author in SELECT
    .fetch()
    .await?;
```

### Complex Queries

```rust
// Chain multiple conditions
let results = Comment::query()
    .where_article_title_contains("Rust")
    .where_user_age_eq(25)
    .where_replies_not_empty()
    .exclude_text()
    .fetch()
    .await?;
```

### CRUD Operations

```rust
// Create
let article = Article::create(CreateArticle {
    title: "New Post".to_string(),
    content: "Content".to_string(),
    author: Some("Author".to_string()),
    tags: Some(vec!["tag1".to_string()]),
}).await?;

// Update
let updated = Article::update(article.id, updated_article).await?;

// Delete
Article::delete(article.id).await?;

// Find by ID
let article = Article::find_by_id(article_id).await?;
```

## Configuration


#### Quick Setup (Default Configuration)

```rust
use juli_orm_core;

#[tokio::main]
async fn main() {
    // Uses default settings: localhost:3246, root/root, app/ormtest
    juli_orm_core::initialize_db().await.unwrap();
    
    // Your application code...
}
```

#### Custom Configuration

```rust
use juli_orm_core::{DatabaseConfig, initialize_db_with_config};

#[tokio::main]
async fn main() {
    let config = DatabaseConfig {
        host: "127.0.0.1".to_string(),
        port: 3246,
        username: "root".to_string(),
        password: "root".to_string(),
        namespace: "myapp".to_string(),
        database: "production".to_string(),
    };
    
    initialize_db_with_config(config).await.unwrap();
    
    // Your application code...
}
```

#### Environment Variables

```rust
use std::env;
use juli_orm_core::{DatabaseConfig, initialize_db_with_config};

#[tokio::main]
async fn main() {
    let config = DatabaseConfig {
        host: env::var("DB_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
        port: env::var("DB_PORT").unwrap_or_else(|_| "3246".to_string()).parse().unwrap_or(3246),
        username: env::var("DB_USERNAME").unwrap_or_else(|_| "root".to_string()),
        password: env::var("DB_PASSWORD").unwrap_or_else(|_| "root".to_string()),
        namespace: env::var("DB_NAMESPACE").unwrap_or_else(|_| "app".to_string()),
        database: env::var("DB_DATABASE").unwrap_or_else(|_| "ormtest".to_string()),
    };
    
    initialize_db_with_config(config).await.unwrap();
    
    // Your application code...
}
```

### Custom Table Names

```rust
#[juli_model(table = "custom_table_name")]
pub struct MyModel {
    // ...
}
```

## Benefits

- **Type Safety** - Compile-time checking for all operations
- **Performance** - Optimized SurrealDB queries
- **Developer Experience** - Intuitive API with auto-completion
- **Extensible** - Easy to add new models and relationships
- **Maintainable** - Clear separation of concerns


## License

This project is licensed under the MPL2 License - see the [LICENSE](LICENSE.MPL2) file for details.

## Acknowledgments

- Built with [SurrealDB](https://surrealdb.com/)
- Inspired by modern ORM patterns with zero compromises

---

**Juli ORM**
