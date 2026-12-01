CREATE TABLE grimoria.instance_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    density text CHECK (density IN ('comfortable', 'compact'))
);
INSERT INTO grimoria.instance_settings DEFAULT VALUES;

CREATE TABLE grimoria.campaign_settings (
    campaign_id uuid PRIMARY KEY REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    density text CHECK (density IN ('comfortable', 'compact'))
);

CREATE TABLE grimoria.account_settings (
    account_id uuid PRIMARY KEY REFERENCES grimoria.accounts(id) ON DELETE CASCADE,
    density text CHECK (density IN ('comfortable', 'compact'))
);

CREATE TABLE grimoria.module_configuration (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton)
);
INSERT INTO grimoria.module_configuration DEFAULT VALUES;

CREATE TABLE grimoria.instance_modules (
    module_id text PRIMARY KEY,
    enabled boolean NOT NULL
);

CREATE TABLE grimoria.campaign_modules (
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    module_id text NOT NULL,
    enabled boolean NOT NULL,
    PRIMARY KEY (campaign_id, module_id)
);
