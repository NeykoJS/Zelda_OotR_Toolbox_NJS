//! The four Kokiri Forest chests of the prudent mode: map hash -> vanilla reward.
pub const CHESTS: [(u64, &str); 4] = [(10831981390482426294, "TBox_Rupee_Green"), (4555665598794293658, "TBox_Rupee_Blue"),
    (9725242744547055868, "TBox_Rupee_Blue"), (12786193094758345086, "TBox_Rupee_Blue")];
pub fn original(hash: u64) -> Option<&'static str> { CHESTS.iter().find(|c| c.0 == hash).map(|c| c.1) }
pub fn sorted_hashes() -> Vec<u64> { let mut v: Vec<u64> = CHESTS.iter().map(|c| c.0).collect(); v.sort(); v }
