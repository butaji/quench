//! dispatch_fast: the lean row handlers of the in-place natives, one per row (`in_place_handler`).
use super::*;
use quench_runtime::vm::engine_types::MAX_IN_PLACE_ROWS;

/// The lean row handler of each row, by row index (`IN_PLACE_ROW_OF`): row `N` is
/// `lane_call_in_place::<N>`. Each row index is below `IN_PLACE_ROWS`, which is at most `MAX_IN_PLACE_ROWS`.
pub(super) const IN_PLACE_HANDLERS: [Handler; MAX_IN_PLACE_ROWS] = [
    lane_call_in_place::<0>, lane_call_in_place::<1>, lane_call_in_place::<2>, lane_call_in_place::<3>, lane_call_in_place::<4>, lane_call_in_place::<5>, lane_call_in_place::<6>, lane_call_in_place::<7>,
    lane_call_in_place::<8>, lane_call_in_place::<9>, lane_call_in_place::<10>, lane_call_in_place::<11>, lane_call_in_place::<12>, lane_call_in_place::<13>, lane_call_in_place::<14>, lane_call_in_place::<15>,
    lane_call_in_place::<16>, lane_call_in_place::<17>, lane_call_in_place::<18>, lane_call_in_place::<19>, lane_call_in_place::<20>, lane_call_in_place::<21>, lane_call_in_place::<22>, lane_call_in_place::<23>,
    lane_call_in_place::<24>, lane_call_in_place::<25>, lane_call_in_place::<26>, lane_call_in_place::<27>, lane_call_in_place::<28>, lane_call_in_place::<29>, lane_call_in_place::<30>, lane_call_in_place::<31>,
    lane_call_in_place::<32>, lane_call_in_place::<33>, lane_call_in_place::<34>, lane_call_in_place::<35>, lane_call_in_place::<36>, lane_call_in_place::<37>, lane_call_in_place::<38>, lane_call_in_place::<39>,
    lane_call_in_place::<40>, lane_call_in_place::<41>, lane_call_in_place::<42>, lane_call_in_place::<43>, lane_call_in_place::<44>, lane_call_in_place::<45>, lane_call_in_place::<46>, lane_call_in_place::<47>,
    lane_call_in_place::<48>, lane_call_in_place::<49>, lane_call_in_place::<50>, lane_call_in_place::<51>, lane_call_in_place::<52>, lane_call_in_place::<53>, lane_call_in_place::<54>, lane_call_in_place::<55>,
    lane_call_in_place::<56>, lane_call_in_place::<57>, lane_call_in_place::<58>, lane_call_in_place::<59>, lane_call_in_place::<60>, lane_call_in_place::<61>, lane_call_in_place::<62>, lane_call_in_place::<63>,
    lane_call_in_place::<64>, lane_call_in_place::<65>, lane_call_in_place::<66>, lane_call_in_place::<67>, lane_call_in_place::<68>, lane_call_in_place::<69>, lane_call_in_place::<70>, lane_call_in_place::<71>,
    lane_call_in_place::<72>, lane_call_in_place::<73>, lane_call_in_place::<74>, lane_call_in_place::<75>, lane_call_in_place::<76>, lane_call_in_place::<77>, lane_call_in_place::<78>, lane_call_in_place::<79>,
    lane_call_in_place::<80>, lane_call_in_place::<81>, lane_call_in_place::<82>, lane_call_in_place::<83>, lane_call_in_place::<84>, lane_call_in_place::<85>, lane_call_in_place::<86>, lane_call_in_place::<87>,
    lane_call_in_place::<88>, lane_call_in_place::<89>, lane_call_in_place::<90>, lane_call_in_place::<91>, lane_call_in_place::<92>, lane_call_in_place::<93>, lane_call_in_place::<94>, lane_call_in_place::<95>,
    lane_call_in_place::<96>, lane_call_in_place::<97>, lane_call_in_place::<98>, lane_call_in_place::<99>, lane_call_in_place::<100>, lane_call_in_place::<101>, lane_call_in_place::<102>, lane_call_in_place::<103>,
    lane_call_in_place::<104>, lane_call_in_place::<105>, lane_call_in_place::<106>, lane_call_in_place::<107>, lane_call_in_place::<108>, lane_call_in_place::<109>, lane_call_in_place::<110>, lane_call_in_place::<111>,
    lane_call_in_place::<112>, lane_call_in_place::<113>, lane_call_in_place::<114>, lane_call_in_place::<115>, lane_call_in_place::<116>, lane_call_in_place::<117>, lane_call_in_place::<118>, lane_call_in_place::<119>,
    lane_call_in_place::<120>, lane_call_in_place::<121>, lane_call_in_place::<122>, lane_call_in_place::<123>, lane_call_in_place::<124>, lane_call_in_place::<125>, lane_call_in_place::<126>, lane_call_in_place::<127>,
    lane_call_in_place::<128>, lane_call_in_place::<129>, lane_call_in_place::<130>, lane_call_in_place::<131>, lane_call_in_place::<132>, lane_call_in_place::<133>, lane_call_in_place::<134>, lane_call_in_place::<135>,
    lane_call_in_place::<136>, lane_call_in_place::<137>, lane_call_in_place::<138>, lane_call_in_place::<139>, lane_call_in_place::<140>, lane_call_in_place::<141>, lane_call_in_place::<142>, lane_call_in_place::<143>,
    lane_call_in_place::<144>, lane_call_in_place::<145>, lane_call_in_place::<146>, lane_call_in_place::<147>, lane_call_in_place::<148>, lane_call_in_place::<149>, lane_call_in_place::<150>, lane_call_in_place::<151>,
    lane_call_in_place::<152>, lane_call_in_place::<153>, lane_call_in_place::<154>, lane_call_in_place::<155>, lane_call_in_place::<156>, lane_call_in_place::<157>, lane_call_in_place::<158>, lane_call_in_place::<159>,
    lane_call_in_place::<160>, lane_call_in_place::<161>, lane_call_in_place::<162>, lane_call_in_place::<163>, lane_call_in_place::<164>, lane_call_in_place::<165>, lane_call_in_place::<166>, lane_call_in_place::<167>,
    lane_call_in_place::<168>, lane_call_in_place::<169>, lane_call_in_place::<170>, lane_call_in_place::<171>, lane_call_in_place::<172>, lane_call_in_place::<173>, lane_call_in_place::<174>, lane_call_in_place::<175>,
    lane_call_in_place::<176>, lane_call_in_place::<177>, lane_call_in_place::<178>, lane_call_in_place::<179>, lane_call_in_place::<180>, lane_call_in_place::<181>, lane_call_in_place::<182>, lane_call_in_place::<183>,
    lane_call_in_place::<184>, lane_call_in_place::<185>, lane_call_in_place::<186>, lane_call_in_place::<187>, lane_call_in_place::<188>, lane_call_in_place::<189>, lane_call_in_place::<190>, lane_call_in_place::<191>,
    lane_call_in_place::<192>, lane_call_in_place::<193>, lane_call_in_place::<194>, lane_call_in_place::<195>, lane_call_in_place::<196>, lane_call_in_place::<197>, lane_call_in_place::<198>, lane_call_in_place::<199>,
    lane_call_in_place::<200>, lane_call_in_place::<201>, lane_call_in_place::<202>, lane_call_in_place::<203>, lane_call_in_place::<204>, lane_call_in_place::<205>, lane_call_in_place::<206>, lane_call_in_place::<207>,
    lane_call_in_place::<208>, lane_call_in_place::<209>, lane_call_in_place::<210>, lane_call_in_place::<211>, lane_call_in_place::<212>, lane_call_in_place::<213>, lane_call_in_place::<214>, lane_call_in_place::<215>,
    lane_call_in_place::<216>, lane_call_in_place::<217>, lane_call_in_place::<218>, lane_call_in_place::<219>, lane_call_in_place::<220>, lane_call_in_place::<221>, lane_call_in_place::<222>, lane_call_in_place::<223>,
    lane_call_in_place::<224>, lane_call_in_place::<225>, lane_call_in_place::<226>, lane_call_in_place::<227>, lane_call_in_place::<228>, lane_call_in_place::<229>, lane_call_in_place::<230>, lane_call_in_place::<231>,
    lane_call_in_place::<232>, lane_call_in_place::<233>, lane_call_in_place::<234>, lane_call_in_place::<235>, lane_call_in_place::<236>, lane_call_in_place::<237>, lane_call_in_place::<238>, lane_call_in_place::<239>,
    lane_call_in_place::<240>, lane_call_in_place::<241>, lane_call_in_place::<242>, lane_call_in_place::<243>, lane_call_in_place::<244>, lane_call_in_place::<245>, lane_call_in_place::<246>, lane_call_in_place::<247>,
    lane_call_in_place::<248>, lane_call_in_place::<249>, lane_call_in_place::<250>, lane_call_in_place::<251>, lane_call_in_place::<252>, lane_call_in_place::<253>, lane_call_in_place::<254>, lane_call_in_place::<255>,
];
