ALTER TABLE grimoria.concentration_checks
    RENAME COLUMN damage_command_id TO trigger_command_id;
ALTER TABLE grimoria.concentration_checks
    ADD COLUMN trigger text NOT NULL DEFAULT 'damage' CHECK (trigger IN ('damage','environment'));
