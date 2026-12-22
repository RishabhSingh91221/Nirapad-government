-- NIRAPAD migration 0023: database guard on alert approval (defect M2, architecture 10.4).
-- An alert reaches approved_shadow only when the required number of distinct approvers, none of
-- them the requester, are recorded in alert_approvals. WARNING needs one; EMERGENCY needs two.
-- The application refuses the direct write too; this trigger is the backstop for any other path.
-- Runs in the same transaction as record_approval, so the approvals inserted there are visible.

CREATE OR REPLACE FUNCTION guard_alert_approval() RETURNS trigger AS $$
DECLARE
    needed INT;
    have   INT;
BEGIN
    IF NEW.state = 'approved_shadow' AND OLD.state IS DISTINCT FROM 'approved_shadow' THEN
        needed := CASE WHEN NEW.level = 'EMERGENCY' THEN 2 ELSE 1 END;
        SELECT count(DISTINCT approver_id) INTO have
          FROM alert_approvals
         WHERE alert_id = NEW.id
           AND decision = 'approve'
           AND approver_id <> NEW.requester_id;
        IF have < needed THEN
            RAISE EXCEPTION 'alert % needs % distinct approvers, has %', NEW.id, needed, have
                USING ERRCODE = 'check_violation';
        END IF;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS alert_drafts_approval_guard ON alert_drafts;
CREATE TRIGGER alert_drafts_approval_guard
    BEFORE UPDATE OF state ON alert_drafts
    FOR EACH ROW EXECUTE FUNCTION guard_alert_approval();
