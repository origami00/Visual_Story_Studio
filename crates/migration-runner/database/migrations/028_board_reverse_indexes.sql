-- Development only. Reverse lookups of live storyboard cards retain the
-- canonical project, work and asset identities established by migration 018.
-- Deleted cards and free notes do not populate these indexes.
CREATE INDEX idx_board_items_asset_version
    ON board_items(asset_version_id,project_id,asset_id,id)
    WHERE deleted_at IS NULL AND asset_version_id IS NOT NULL;
CREATE INDEX idx_board_items_story_node
    ON board_items(node_id,work_id,project_id,id)
    WHERE deleted_at IS NULL AND node_id IS NOT NULL;
