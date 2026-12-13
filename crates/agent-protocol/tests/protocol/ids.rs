use std::collections::HashSet;
use std::str::FromStr;

use agent_protocol::{ApprovalId, ItemId, ProtocolError, RequestId, SubAgentId, ThreadId, TurnId};
use serde::Serialize;
use serde::de::DeserializeOwned;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn round_trip<T>(value: &T) -> Result<T, Box<dyn std::error::Error>>
where
    T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value)?;
    let decoded: T = serde_json::from_str(&json)?;
    assert_eq!(&decoded, value);
    Ok(decoded)
}

#[test]
fn newtype_ids_round_trip_and_validate() -> TestResult {
    let thread_id = ThreadId::new_v4();
    let turn_id = TurnId::new_v4();
    let item_id = ItemId::new_v4();
    let request_id = RequestId::new_v4();
    let approval_id = ApprovalId::new_v4();
    let sub_agent_id = SubAgentId::new_v4();

    assert_eq!(ThreadId::from_str(thread_id.as_str())?, thread_id);
    assert_eq!(TurnId::from_str(turn_id.as_str())?, turn_id);
    assert_eq!(ItemId::from_str(item_id.as_str())?, item_id);
    assert_eq!(RequestId::from_str(request_id.as_str())?, request_id);
    assert_eq!(ApprovalId::from_str(approval_id.as_str())?, approval_id);
    assert_eq!(SubAgentId::from_str(sub_agent_id.as_str())?, sub_agent_id);

    round_trip(&thread_id)?;
    round_trip(&turn_id)?;
    round_trip(&item_id)?;
    round_trip(&request_id)?;
    round_trip(&approval_id)?;
    round_trip(&sub_agent_id)?;

    let mut set = HashSet::new();
    set.insert(thread_id.clone());
    assert!(set.contains(&thread_id));
    assert_eq!(format!("{thread_id}"), thread_id.as_str());

    assert!(matches!(
        ThreadId::from_str(""),
        Err(ProtocolError::EmptyId { kind: "ThreadId" })
    ));
    assert!(matches!(
        RequestId::from_str("   "),
        Err(ProtocolError::EmptyId { kind: "RequestId" })
    ));

    Ok(())
}
