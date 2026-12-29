use anyhow::Result;
use patchhive_product_core::scheduling::{
    self, ProductSchedule, SaveSchedule, DEFAULT_SCHEDULE_APPROVAL_POLICY,
};

use crate::models::{ScanParams, ScanSchedule};

use super::schema::connect;

const PRODUCT: &str = "signal-hive";
const ACTION: &str = "scan";

fn scan_schedule(record: ProductSchedule) -> Result<ScanSchedule> {
    let params: ScanParams = record.decode_payload()?;
    Ok(ScanSchedule {
        name: record.name,
        target_selection_mode: params.target_selection_mode(),
        params,
        cadence_hours: record.cadence_hours,
        enabled: record.enabled,
        created_at: record.created_at,
        updated_at: record.updated_at,
        next_run_at: record.next_run_at,
        last_execution: record.last_execution,
    })
}

/// Moves `scan_schedules` rows into the shared table. This runs on every start, so a
/// row left behind would bring back a schedule the operator has deleted.
pub(crate) fn migrate_legacy_scan_schedules(conn: &rusqlite::Connection) -> Result<()> {
    scheduling::init_schema(conn)?;
    let tx = conn.unchecked_transaction()?;
    tx.execute_batch(
        r#"
        INSERT OR IGNORE INTO patchhive_product_schedules(
            id, name, product, action_id, payload_json, target_selection_mode, cadence_hours, enabled,
            approval_policy, created_at, updated_at, next_run_at, last_run_at,
            last_run_id, last_status, last_error
        )
        SELECT
            'signal-hive:scan:' || name,
            name,
            'signal-hive',
            'scan',
            params_json,
            CASE
                WHEN json_extract(params_json, '$.search_query') LIKE 'repo:%' THEN 'direct'
                ELSE 'discovery'
            END,
            cadence_hours,
            enabled,
            'read_only_auto',
            created_at,
            updated_at,
            next_run_at,
            last_run_at,
            last_scan_id,
            last_status,
            last_error
        FROM scan_schedules
        WHERE json_valid(params_json);

        DELETE FROM scan_schedules WHERE json_valid(params_json);

        UPDATE patchhive_product_schedules
        SET target_selection_mode = CASE
            WHEN json_extract(payload_json, '$.search_query') LIKE 'repo:%' THEN 'direct'
            ELSE 'discovery'
        END
        WHERE product = 'signal-hive' AND action_id = 'scan' AND json_valid(payload_json);
        "#,
    )?;
    tx.commit()?;
    Ok(())
}

pub fn list_scan_schedules() -> Result<Vec<ScanSchedule>> {
    let conn = connect()?;
    scheduling::list(&conn, PRODUCT, ACTION)?
        .into_iter()
        .map(scan_schedule)
        .collect()
}

pub fn get_scan_schedule(name: &str) -> Result<Option<ScanSchedule>> {
    let conn = connect()?;
    scheduling::get(&conn, PRODUCT, ACTION, name)?
        .map(scan_schedule)
        .transpose()
}

pub fn save_scan_schedule(
    name: &str,
    params: &ScanParams,
    cadence_hours: u32,
    enabled: bool,
) -> Result<()> {
    let conn = connect()?;
    let payload = serde_json::to_value(params)?;
    scheduling::save(
        &conn,
        SaveSchedule {
            name,
            product: PRODUCT,
            action_id: ACTION,
            payload: &payload,
            target_selection_mode: params.target_selection_mode(),
            cadence_hours,
            enabled,
            approval_policy: DEFAULT_SCHEDULE_APPROVAL_POLICY,
        },
    )?;
    Ok(())
}

pub fn delete_scan_schedule(name: &str) -> Result<()> {
    let conn = connect()?;
    scheduling::delete(&conn, PRODUCT, ACTION, name)?;
    Ok(())
}

pub fn claim_due_scan_schedules(limit: usize) -> Result<Vec<ScanSchedule>> {
    let mut conn = connect()?;
    scheduling::claim_due(&mut conn, PRODUCT, ACTION, limit)?
        .into_iter()
        .map(scan_schedule)
        .collect()
}

pub fn record_scan_schedule_result(
    name: &str,
    result: scheduling::ScheduleExecutionResult,
) -> Result<()> {
    let conn = connect()?;
    scheduling::record_result(&conn, PRODUCT, ACTION, name, result)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_deleted_legacy_schedule_stays_deleted_on_the_next_start() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        super::super::schema::init_schema(&conn).unwrap();
        conn.execute_batch(
            "INSERT INTO scan_schedules (name, params_json, cadence_hours, created_at, updated_at, next_run_at)
             VALUES ('weekly', '{\"search_query\":\"topic:rust\"}', 168, 't', 't', 't'),
                    ('broken', 'not json', 168, 't', 't', 't');",
        )
        .unwrap();
        migrate_legacy_scan_schedules(&conn).unwrap();
        assert!(scheduling::delete(&conn, PRODUCT, ACTION, "weekly").unwrap());
        migrate_legacy_scan_schedules(&conn).unwrap();
        assert!(scheduling::list(&conn, PRODUCT, ACTION).unwrap().is_empty());
        let left: String = conn
            .query_row("SELECT group_concat(name) FROM scan_schedules", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(left, "broken");
    }
}
