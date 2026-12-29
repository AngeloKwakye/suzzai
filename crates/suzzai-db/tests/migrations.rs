use sqlx::PgPool;

#[sqlx::test(migrations = false)]
async fn becomes_ready_once_migrated_and_can_be_rerun(pool: PgPool) {
    assert!(!suzzai_db::is_ready(&pool).await.unwrap());
    suzzai_db::migrate(&pool).await.unwrap();
    assert!(suzzai_db::is_ready(&pool).await.unwrap());
    suzzai_db::migrate(&pool).await.unwrap();
}

#[sqlx::test(migrations = "./migrations")]
async fn updated_at_trigger_advances_the_timestamp(pool: PgPool) {
    for sql in [
        "CREATE TABLE t (n int, updated_at timestamptz NOT NULL)",
        "CREATE TRIGGER t_updated BEFORE UPDATE ON t FOR EACH ROW EXECUTE FUNCTION set_updated_at()",
        "INSERT INTO t VALUES (1, 'epoch')",
        "UPDATE t SET n = 2",
    ] {
        sqlx::query(sql).execute(&pool).await.unwrap();
    }
    let advanced: bool = sqlx::query_scalar("SELECT updated_at > 'epoch' FROM t")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(advanced);
}
