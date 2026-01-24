// Example of formatted Router Setup

use actix_web::{web, App, HttpServer};

fn main() {
    HttpServer::new(|| {
        App::new()
            .route("/", web::get().to(|| async { "Hello, World!" }))
    })
    .bind("127.0.0.1:8080")
    .expect("Failed to bind server")
    .run()
    .unwrap();
}