use juli_orm::{juli_model, juli_register_fields};
use juli_orm_core::ForeignKey;
use rocket::{delete, get, patch, post, routes, serde::json::Json};
use serde::{Deserialize, Serialize};
use surrealdb::sql::Thing;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[juli_register_fields]
#[juli_model()]
pub struct Article {
    pub id: Thing,
    pub text: String,
    pub ugabuga: Option<String>,
    pub lampka: Option<String>,
    pub optional_field_10: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[juli_register_fields]
#[juli_model()]
pub struct Rating {
    pub id: Thing,
    pub number: i32,
    pub text: String,
    pub lampka: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[juli_register_fields]
#[juli_model()]
pub struct ResponseComment {
    pub id: Thing,
    pub number: i32,
    pub text: String,
    pub lampka: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
#[juli_model(
    table = "comment",
    foreign_keys(
        article = "Article",
        rating = "Rating",
        response_comment = "ResponseComment"
    )
)]
pub struct Comment {
    pub id: Thing,
    pub text: String,
    pub article: Option<ForeignKey<Article>>,
    pub rating: Option<ForeignKey<Rating>>,
    pub response_comment: Option<Vec<ForeignKey<ResponseComment>>>,
    pub optional_field: Option<String>,
    pub optional_field_2: Option<String>,
}


#[post("/article", data = "<article>")]
pub async fn create_article(article: Json<CreateArticle>) -> Result<Json<Article>, String> {
    match Article::manage().create(article.into_inner()).await {
        Ok(created) => Ok(Json(created)),
        Err(e) => Err(format!("Failed to create article: {:?}", e)),
    }
}

#[post("/rating", data = "<rating>")]
pub async fn create_rating(rating: Json<CreateRating>) -> Result<Json<Rating>, String> {
    match Rating::manage().create(rating.into_inner()).await {
        Ok(created) => Ok(Json(created)),
        Err(e) => Err(format!("Failed to create rating: {:?}", e)),
    }
}

#[post("/response_comment", data = "<response_comment>")]
pub async fn create_response_comment(
    response_comment: Json<CreateResponseComment>,
) -> Result<Json<ResponseComment>, String> {
    match ResponseComment::manage()
        .create(response_comment.into_inner())
        .await
    {
        Ok(created) => Ok(Json(created)),
        Err(e) => Err(format!("Failed to create response comment: {:?}", e)),
    }
}

#[get("/article/<id>")]
pub async fn get_article(id: String) -> Result<Json<Article>, String> {
    match Article::manage().find_by_id(id).await {
        Ok(Some(article)) => Ok(Json(article)),
        Ok(None) => Err("Article not found".to_string()),
        Err(e) => Err(format!("Failed to get article: {:?}", e)),
    }
}

#[patch("/article/<id>", data = "<article>")]
pub async fn update_article(id: String, article: Json<Article>) -> Result<Json<Article>, String> {
    let record_id = Thing::from(("article", id.as_str()));
    match Article::manage()
        .update(record_id, article.into_inner())
        .await
    {
        Ok(updated) => Ok(Json(updated)),
        Err(e) => Err(format!("Failed to update article: {:?}", e)),
    }
}

#[delete("/article/<id>")]
pub async fn delete_article(id: String) -> Result<String, String> {
    let record_id = Thing::from(("article", id.as_str()));
    match Article::manage().delete(record_id).await {
        Ok(_) => Ok("Article deleted successfully".to_string()),
        Err(e) => Err(format!("Failed to delete article: {:?}", e)),
    }
}


#[post("/comment", data = "<comment>")]
pub async fn create_comment(comment: Json<CreateComment>) -> Result<Json<Comment>, String> {
    match Comment::manage().create(comment.into_inner()).await {
        Ok(created) => Ok(Json(created)),
        Err(e) => Err(format!("Failed to create comment: {:?}", e)),
    }
}


#[patch("/comment_patch/<id>", data = "<comment>")]
pub async fn update_comment_patch(
    id: String,
    comment: Json<Comment>,
) -> Result<Json<Comment>, String> {
    let record_id = Thing::from(("comment", id.as_str()));
    match Comment::manage()
        .update(record_id, comment.into_inner())
        .await
    {
        Ok(updated) => {
            println!("Updated comment: {:?}", updated);
            Ok(Json(updated))
        }
        Err(e) => Err(format!("Failed to update comment: {:?}", e)),
    }
}

#[get("/comment/<id>")]
pub async fn get_comment(id: String) -> Result<Json<Comment>, String> {

    match Comment::manage().find_by_id(id).await {
        Ok(Some(comment)) => Ok(Json(comment)),
        Ok(None) => Err("Comment not found".to_string()),
        Err(e) => Err(format!("Failed to get comment: {:?}", e)),
    }
}

#[get("/query_examples")]
pub async fn query_examples() -> Result<Json<Vec<Article>>, String> {
    let articles = Article::query()
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(articles))
}

#[get("/query_rating")]
pub async fn query_rating() -> Result<Json<Vec<Rating>>, String> {
    let ratings = Rating::query()
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(ratings))
}

#[get("/foreign_key_query_examples")]
pub async fn foreign_key_query_examples() -> Result<Json<Vec<Comment>>, String> {

    match Comment::query().fetch().await {
        Ok(comments) => {
            println!("Successfully fetched {} comments", comments.len());
            Ok(Json(comments))
        }
        Err(e) => {
            println!("Error fetching comments: {:?}", e);
            Err(format!("Query failed: {:?}", e))
        }
    }
}

#[get("/comments_by_article_text/<text>")]
pub async fn comments_by_article_text(text: String) -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_article_text_eq(text) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}

#[get("/comments_by_article_ugabuga/<ugabuga>")]
pub async fn comments_by_article_ugabuga(ugabuga: String) -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_article_ugabuga_eq(Some(ugabuga)) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}


#[get("/comment_by_id/<id>")]
pub async fn get_comment_by_id(id: String) -> Result<Json<Comment>, String> {
    let record_id = Thing::from(("comment", id.as_str()));
    let comment = Comment::query()
        .where_id_eq(record_id)
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;
    Ok(Json(comment[0].clone()))
}


#[get("/comments_by_text_contains/<text>")]
pub async fn comments_by_text_contains(text: String) -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_text_contains(text) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}

#[get("/comments_by_article_text_contains/<text>")]
pub async fn comments_by_article_text_contains(text: String) -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_article_text_contains(text) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}

#[get("/articles_by_text_contains/<text>")]
pub async fn articles_by_text_contains(text: String) -> Result<Json<Vec<Article>>, String> {
    let articles = Article::query()
        .where_text_contains(text) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(articles))
}


#[get("/comments_with_response_comments_not_empty")]
pub async fn comments_with_response_comments_not_empty() -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_response_comment_not_empty() 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}

#[get("/comments_with_response_comments_empty")]
pub async fn comments_with_response_comments_empty() -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_response_comment_empty() 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}

#[get("/comments_by_article_lampka/<lampka>")]
pub async fn comments_by_article_lampka(lampka: String) -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_article_lampka_eq(Some(lampka)) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}

#[get("/comments_by_article_lampka_contains/<lampka>")]
pub async fn comments_by_article_lampka_contains(
    lampka: String,
) -> Result<Json<Vec<Comment>>, String> {
    let comments = Comment::query()
        .where_article_lampka_contains(lampka) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}


#[get("/comments_with_specific_response_comment/<response_comment_id>")]
pub async fn comments_with_specific_response_comment(
    response_comment_id: String,
) -> Result<Json<Vec<Comment>>, String> {
    let fk: ForeignKey<ResponseComment> = juli_orm_core::ForeignKey::new(surrealdb::sql::Thing::from((
        "responsecomment",
        response_comment_id.as_str(),
    )));
    let comments = Comment::query()
        .where_response_comment_contains_fk(fk.id) 
        .fetch()
        .await
        .map_err(|e| format!("Query failed: {:?}", e))?;

    Ok(Json(comments))
}

#[rocket::main]
async fn main() {
    
    if let Err(e) = juli_orm_core::initialize_db().await {
        eprintln!("Failed to initialize database: {:?}", e);
        return;
    }

    
    
    
    
    
    
    
    
    
    
    
    
    

    
    
    
    
    
    
    
    
    
    
    
    
    
    
    
    
    

    println!("Starting server...");

    rocket::build()
        .mount("/", routes![
            
            create_article,
            get_article,
            update_article,
            delete_article,
            
            create_comment,
            get_comment,
            get_comment_by_id,
            
            create_rating,
            create_response_comment,
            
            query_examples,
            foreign_key_query_examples,
            comments_by_article_text,
            comments_by_article_ugabuga,
            query_rating,
            update_comment_patch,
            
            comments_by_text_contains,
            comments_by_article_text_contains,
            articles_by_text_contains,
            
            comments_with_response_comments_not_empty,
            comments_with_response_comments_empty,
            comments_by_article_lampka,
            comments_by_article_lampka_contains,
            comments_with_specific_response_comment,
        ])
        .launch()
        .await
        .unwrap();
}
