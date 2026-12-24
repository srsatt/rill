ALTER TABLE summaries ADD COLUMN card_json TEXT CHECK (card_json IS NULL OR json_valid(card_json));
ALTER TABLE summaries ADD COLUMN card_source_id TEXT;
ALTER TABLE user_document_presentations ADD COLUMN card_json TEXT CHECK (card_json IS NULL OR json_valid(card_json));
