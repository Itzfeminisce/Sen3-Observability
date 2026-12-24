//! The real binary saves a copy of its database before it migrates it.

#[tokio::test]
async fn an_update_saves_a_copy_of_the_database_first() {
    crate::common::crash::assert_update_saves_a_copy().await;
}
