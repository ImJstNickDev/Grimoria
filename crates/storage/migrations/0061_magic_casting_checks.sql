ALTER TABLE grimoria.magic_casts DROP CONSTRAINT magic_casts_status_check;
ALTER TABLE grimoria.magic_casts ADD CHECK (status IN
    ('prepared','announced','confirmed','cancelled','resolved','interrupted','delayed'));
