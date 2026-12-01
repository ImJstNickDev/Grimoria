ALTER TABLE grimoria.builder_drafts
    ADD COLUMN multiclass boolean CHECK (multiclass IS NULL OR mode = 'guided'),
    ADD COLUMN wizard_step text
    CHECK (wizard_step IS NULL OR (mode = 'guided' AND wizard_step IN (
        'species', 'class', 'background', 'abilities', 'features', 'proficiencies',
        'options', 'hp', 'spells', 'equipment', 'profile'
    )));
