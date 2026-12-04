-- NULL preserves the original, viewport-specific crop on migrated portraits.
ALTER TABLE grimoria.character_illustrations
    ADD COLUMN focal_point smallint[] CHECK (
        focal_point IS NULL OR (
            array_ndims(focal_point) = 1 AND array_lower(focal_point, 1) = 1
            AND cardinality(focal_point) = 2 AND array_position(focal_point, NULL) IS NULL
            AND focal_point[1] BETWEEN 0 AND 100 AND focal_point[2] BETWEEN 0 AND 100
        )
    );
