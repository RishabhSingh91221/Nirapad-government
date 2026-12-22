DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'geo_units_valid_period_check'
    ) THEN
        ALTER TABLE geo_units
            ADD CONSTRAINT geo_units_valid_period_check
            CHECK (valid_to IS NULL OR valid_to > valid_from);
    END IF;
END
$$;

CREATE OR REPLACE FUNCTION enforce_geo_child_period()
RETURNS TRIGGER
LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.parent_id IS NOT NULL AND NOT EXISTS (
        SELECT 1
          FROM geo_units parent
         WHERE parent.id = NEW.parent_id
           AND parent.valid_from <= NEW.valid_from
           AND (
               parent.valid_to IS NULL
               OR (NEW.valid_to IS NOT NULL AND NEW.valid_to <= parent.valid_to)
           )
    ) THEN
        RAISE EXCEPTION 'child validity period must be within parent validity period'
            USING ERRCODE = 'check_violation';
    END IF;
    IF EXISTS (
        SELECT 1
          FROM geo_units child
         WHERE child.parent_id = NEW.id
           AND (
               child.valid_from < NEW.valid_from
               OR (
                   NEW.valid_to IS NOT NULL
                   AND (child.valid_to IS NULL OR child.valid_to > NEW.valid_to)
               )
           )
    ) THEN
        RAISE EXCEPTION 'parent validity period cannot exclude an existing child'
            USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END
$$;

DROP TRIGGER IF EXISTS geo_units_child_period_guard ON geo_units;
CREATE TRIGGER geo_units_child_period_guard
    BEFORE INSERT OR UPDATE OF parent_id, valid_from, valid_to ON geo_units
    FOR EACH ROW EXECUTE FUNCTION enforce_geo_child_period();
