CREATE TABLE grimoria.inventory_deposits (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    session_id uuid,
    origin_character_id uuid,
    origin_joined_at timestamptz,
    created_by uuid NOT NULL REFERENCES grimoria.accounts(id),
    name text NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 160),
    context text NOT NULL CHECK (char_length(btrim(context)) BETWEEN 1 AND 160),
    description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 4000),
    audience text NOT NULL CHECK (audience IN ('hidden', 'campaign', 'selected')),
    available boolean NOT NULL DEFAULT true,
    returned boolean NOT NULL DEFAULT false,
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    coins jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(coins) = 'object'),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (campaign_id, id),
    CHECK ((origin_character_id IS NULL) = (origin_joined_at IS NULL)),
    FOREIGN KEY (campaign_id, origin_character_id)
        REFERENCES grimoria.character_sheets(campaign_id, character_id),
    FOREIGN KEY (campaign_id, session_id) REFERENCES grimoria.game_sessions(campaign_id, id)
);
CREATE INDEX inventory_deposits_in_campaign ON grimoria.inventory_deposits(campaign_id, created_at DESC, id);

CREATE TABLE grimoria.inventory_deposit_access (
    campaign_id uuid NOT NULL,
    deposit_id uuid NOT NULL,
    character_id uuid NOT NULL,
    joined_at timestamptz NOT NULL,
    PRIMARY KEY (deposit_id, character_id),
    FOREIGN KEY (campaign_id, deposit_id) REFERENCES grimoria.inventory_deposits(campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE
);

CREATE TABLE grimoria.inventory_items (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL REFERENCES grimoria.campaigns(id) ON DELETE CASCADE,
    character_id uuid,
    deposit_id uuid,
    quantity bigint NOT NULL CHECK (quantity >= 0 AND quantity <= 9007199254740991),
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    definition jsonb NOT NULL CHECK (jsonb_typeof(definition) = 'object'),
    runtime jsonb NOT NULL DEFAULT '{}' CHECK (jsonb_typeof(runtime) = 'object'),
    secrets jsonb NOT NULL DEFAULT '[]' CHECK (jsonb_typeof(secrets) = 'array'),
    acquired_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    UNIQUE (campaign_id, id),
    CHECK (num_nonnulls(character_id, deposit_id) = 1),
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, deposit_id) REFERENCES grimoria.inventory_deposits(campaign_id, id) ON DELETE CASCADE
);
CREATE INDEX inventory_items_on_sheet ON grimoria.inventory_items(campaign_id, character_id, id) WHERE character_id IS NOT NULL AND quantity > 0;
CREATE INDEX inventory_items_in_deposit ON grimoria.inventory_items(campaign_id, deposit_id, id) WHERE deposit_id IS NOT NULL AND quantity > 0;

CREATE TABLE grimoria.inventory_item_revelations (
    campaign_id uuid NOT NULL,
    item_id uuid NOT NULL,
    property_id uuid NOT NULL,
    character_id uuid NOT NULL,
    joined_at timestamptz NOT NULL,
    PRIMARY KEY (item_id, property_id, character_id),
    FOREIGN KEY (campaign_id, item_id) REFERENCES grimoria.inventory_items(campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, character_id) REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE
);
CREATE INDEX inventory_revelations_by_audience
    ON grimoria.inventory_item_revelations(campaign_id, character_id, joined_at, item_id);

CREATE TABLE grimoria.inventory_offers (
    id uuid PRIMARY KEY,
    campaign_id uuid NOT NULL,
    item_id uuid NOT NULL,
    sender_character_id uuid NOT NULL,
    sender_joined_at timestamptz NOT NULL,
    recipient_character_id uuid NOT NULL,
    recipient_joined_at timestamptz NOT NULL,
    quantity bigint NOT NULL CHECK (quantity BETWEEN 1 AND 9007199254740991),
    reason text NOT NULL CHECK (char_length(reason) <= 500),
    status text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'accepted', 'declined', 'cancelled')),
    revision integer NOT NULL DEFAULT 1 CHECK (revision > 0),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    CHECK (sender_character_id <> recipient_character_id),
    FOREIGN KEY (campaign_id, item_id) REFERENCES grimoria.inventory_items(campaign_id, id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, sender_character_id) REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE,
    FOREIGN KEY (campaign_id, recipient_character_id) REFERENCES grimoria.character_sheets(campaign_id, character_id) ON DELETE CASCADE
);
CREATE INDEX inventory_offers_sent ON grimoria.inventory_offers(campaign_id, sender_character_id, sender_joined_at, created_at DESC, id);
CREATE INDEX inventory_offers_received ON grimoria.inventory_offers(campaign_id, recipient_character_id, recipient_joined_at, created_at DESC, id);

ALTER TABLE grimoria.notifications DROP CONSTRAINT notifications_target_kind_check;
ALTER TABLE grimoria.notifications
    ADD CHECK (target_kind IN ('roll','publication','chat','experience','inventoryOffer'));
