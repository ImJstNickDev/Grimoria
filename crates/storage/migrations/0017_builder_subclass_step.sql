-- Migration 0016 added an unnamed check across mode and wizard_step.
ALTER TABLE grimoria.builder_drafts
    DROP CONSTRAINT builder_drafts_check3,
    ADD CONSTRAINT builder_drafts_wizard_step_check
    CHECK (wizard_step IS NULL OR (mode = 'guided' AND wizard_step IN (
        'species', 'class', 'subclass', 'background', 'abilities', 'features',
        'proficiencies', 'options', 'hp', 'spells', 'equipment', 'profile'
    )));
