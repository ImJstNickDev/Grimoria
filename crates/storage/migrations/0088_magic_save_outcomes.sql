-- An explicit table decision belongs to one application of the shared roll.
ALTER TABLE grimoria.magic_hit_point_results
    ADD COLUMN save_outcome text CHECK (save_outcome IN ('failed', 'succeeded'));
