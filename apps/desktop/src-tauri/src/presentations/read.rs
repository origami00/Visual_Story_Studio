use super::*;

pub(super) fn context(db: &Connection, project: &str, document: &str) -> Result<(), String> {
    if !ids::valid_id(project) || !ids::valid_id(document) {
        return Err(INVALID.into());
    }
    let valid:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM documents d JOIN works w ON w.id=d.work_id JOIN projects p ON p.id=w.project_id
        WHERE d.id=?1 AND p.id=?2 AND p.deleted_at IS NULL AND w.deleted_at IS NULL AND w.archived_at IS NULL AND d.deleted_at IS NULL AND d.status<>'archived')",params![document,project],|r|r.get(0)).map_err(sql)?;
    if !valid {
        return Err(MISSING.into());
    }
    Ok(())
}
fn metadata(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<Value> {
    let raw: String = row.get(column)?;
    let value: Value = serde_json::from_str(&raw).map_err(|_| rusqlite::Error::InvalidQuery)?;
    if !value.is_object() {
        return Err(rusqlite::Error::InvalidQuery);
    }
    Ok(value)
}

pub(super) fn catalog(db: &Connection, project: &str, document: &str) -> Result<Catalog, String> {
    context(db, project, document)?;
    let mut data = Catalog {
        available: available(db)?,
        project_id: project.into(),
        snapshot: String::new(),
        revision: 0,
        works: vec![],
        nodes: vec![],
        characters: vec![],
        events: vec![],
        event_work_links: vec![],
        character_work_links: vec![],
        presentations: vec![],
        scene_characters: vec![],
        incident_profiles: vec![],
    };
    if !data.available {
        return Ok(data);
    }
    data.revision = db
        .query_row(
            "SELECT story_usage_revision FROM projects WHERE id=?1",
            [project],
            |r| r.get(0),
        )
        .map_err(sql)?;
    let mut q=db.prepare("SELECT id,name,revision,(deleted_at IS NOT NULL OR archived_at IS NOT NULL) FROM works WHERE project_id=?1 ORDER BY id").map_err(sql)?;
    data.works = q
        .query_map([project], |r| {
            Ok(Named {
                id: r.get(0)?,
                name: r.get(1)?,
                revision: r.get(2)?,
                archived: r.get(3)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT n.id,n.work_id,n.title,n.level_id,n.revision,n.deleted_at IS NOT NULL FROM story_nodes n JOIN works w ON w.id=n.work_id WHERE w.project_id=?1 ORDER BY n.id").map_err(sql)?;
    data.nodes = q
        .query_map([project], |r| {
            Ok(Node {
                id: r.get(0)?,
                work_id: r.get(1)?,
                name: r.get(2)?,
                level_id: r.get(3)?,
                revision: r.get(4)?,
                archived: r.get(5)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,name,revision,(deleted_at IS NOT NULL OR status='archived') FROM characters WHERE project_id=?1 ORDER BY id").map_err(sql)?;
    data.characters = q
        .query_map([project], |r| {
            Ok(Named {
                id: r.get(0)?,
                name: r.get(1)?,
                revision: r.get(2)?,
                archived: r.get(3)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,title,revision,(deleted_at IS NOT NULL OR status='archived') FROM story_events WHERE project_id=?1 ORDER BY id").map_err(sql)?;
    data.events = q
        .query_map([project], |r| {
            Ok(Named {
                id: r.get(0)?,
                name: r.get(1)?,
                revision: r.get(2)?,
                archived: r.get(3)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,event_id,work_id,status='active' FROM event_work_links WHERE project_id=?1 ORDER BY id").map_err(sql)?;
    data.event_work_links = q
        .query_map([project], |r| {
            Ok(EventWork {
                id: r.get(0)?,
                event_id: r.get(1)?,
                work_id: r.get(2)?,
                active: r.get(3)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT l.id,l.character_id,l.work_id,coalesce(l.display_name,c.name),l.revision,l.status='active' FROM character_work_links l LEFT JOIN characters c ON c.id=l.character_id AND c.project_id=l.project_id WHERE l.project_id=?1 ORDER BY l.id").map_err(sql)?;
    data.character_work_links = q
        .query_map([project], |r| {
            Ok(CharacterWork {
                id: r.get(0)?,
                character_id: r.get(1)?,
                work_id: r.get(2)?,
                name: r.get(3)?,
                revision: r.get(4)?,
                active: r.get(5)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,event_work_link_id,event_id,work_id,node_id,presentation_type,viewpoint_character_id,reveal_order,is_primary,description,deleted_at IS NOT NULL,revision,metadata_json FROM event_presentations WHERE project_id=?1 ORDER BY id").map_err(sql)?;
    data.presentations = q
        .query_map([project], |r| {
            Ok(Presentation {
                id: r.get(0)?,
                event_work_link_id: r.get(1)?,
                event_id: r.get(2)?,
                work_id: r.get(3)?,
                node_id: r.get(4)?,
                fields: PresentationFields {
                    presentation_type: r.get(5)?,
                    viewpoint_character_id: r.get(6)?,
                    reveal_order: r.get(7)?,
                    is_primary: r.get(8)?,
                    description: r.get(9)?,
                },
                archived: r.get(10)?,
                revision: r.get(11)?,
                metadata: metadata(r, 12)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT id,character_work_link_id,character_id,work_id,node_id,description,deleted_at IS NOT NULL,revision,metadata_json FROM story_node_character_links WHERE project_id=?1 ORDER BY id").map_err(sql)?;
    data.scene_characters = q
        .query_map([project], |r| {
            Ok(CastLink {
                id: r.get(0)?,
                character_work_link_id: r.get(1)?,
                character_id: r.get(2)?,
                work_id: r.get(3)?,
                node_id: r.get(4)?,
                description: r.get(5)?,
                archived: r.get(6)?,
                revision: r.get(7)?,
                metadata: metadata(r, 8)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    let mut q=db.prepare("SELECT event_id,protagonist_id,initial_equilibrium,disruption,new_desire,dramatic_question,initial_obstacle,life_change_description,deleted_at IS NOT NULL,revision,metadata_json FROM inciting_incident_profiles WHERE project_id=?1 ORDER BY event_id").map_err(sql)?;
    data.incident_profiles = q
        .query_map([project], |r| {
            Ok(Incident {
                event_id: r.get(0)?,
                fields: IncidentFields {
                    protagonist_id: r.get(1)?,
                    initial_equilibrium: r.get(2)?,
                    disruption: r.get(3)?,
                    new_desire: r.get(4)?,
                    dramatic_question: r.get(5)?,
                    initial_obstacle: r.get(6)?,
                    life_change_description: r.get(7)?,
                },
                archived: r.get(8)?,
                revision: r.get(9)?,
                metadata: metadata(r, 10)?,
            })
        })
        .map_err(sql)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| CORRUPT)?;
    validate(&data)?;
    data.snapshot = digest(&serde_jcs::to_vec(&data).map_err(|_| CORRUPT)?);
    Ok(data)
}

pub(super) fn validate(data: &Catalog) -> Result<(), String> {
    if !ids::valid_id(&data.project_id) || !(0..=MAX).contains(&data.revision) {
        return Err(CORRUPT.into());
    }
    let works: HashMap<_, _> = data.works.iter().map(|w| (&w.id, w)).collect();
    let nodes: HashMap<_, _> = data.nodes.iter().map(|n| (&n.id, n)).collect();
    let characters: HashMap<_, _> = data.characters.iter().map(|c| (&c.id, c)).collect();
    let events: HashMap<_, _> = data.events.iter().map(|e| (&e.id, e)).collect();
    if works.len() != data.works.len()
        || nodes.len() != data.nodes.len()
        || characters.len() != data.characters.len()
        || events.len() != data.events.len()
    {
        return Err(CORRUPT.into());
    }
    for record in data
        .works
        .iter()
        .chain(&data.characters)
        .chain(&data.events)
    {
        if !ids::valid_id(&record.id)
            || !revision(record.revision)
            || !label(&record.name, usize::MAX)
        {
            return Err(CORRUPT.into());
        }
    }
    for n in &data.nodes {
        if !ids::valid_id(&n.id)
            || !ids::valid_id(&n.level_id)
            || !works.contains_key(&n.work_id)
            || !revision(n.revision)
            || !label(&n.name, usize::MAX)
        {
            return Err(CORRUPT.into());
        }
    }
    let event_links: HashMap<_, _> = data.event_work_links.iter().map(|l| (&l.id, l)).collect();
    let character_links: HashMap<_, _> = data
        .character_work_links
        .iter()
        .map(|l| (&l.id, l))
        .collect();
    if event_links.len() != data.event_work_links.len()
        || character_links.len() != data.character_work_links.len()
    {
        return Err(CORRUPT.into());
    }
    for l in &data.event_work_links {
        if !ids::valid_id(&l.id)
            || !events.contains_key(&l.event_id)
            || !works.contains_key(&l.work_id)
        {
            return Err(CORRUPT.into());
        }
    }
    for l in &data.character_work_links {
        if !ids::valid_id(&l.id)
            || !characters.contains_key(&l.character_id)
            || !works.contains_key(&l.work_id)
            || !revision(l.revision)
            || !label(&l.name, usize::MAX)
        {
            return Err(CORRUPT.into());
        }
    }
    let mut seen = HashSet::new();
    for p in &data.presentations {
        let link = event_links.get(&p.event_work_link_id).ok_or(CORRUPT)?;
        let node = nodes.get(&p.node_id).ok_or(CORRUPT)?;
        let event = events.get(&p.event_id).ok_or(CORRUPT)?;
        let viewpoint = p
            .fields
            .viewpoint_character_id
            .as_ref()
            .map(|id| characters.get(id).copied().ok_or(CORRUPT))
            .transpose()?;
        if !ids::valid_id(&p.id)
            || !seen.insert(&p.id)
            || !revision(p.revision)
            || link.event_id != p.event_id
            || link.work_id != p.work_id
            || node.work_id != p.work_id
            || !label(&p.fields.presentation_type, 64)
            || !(0..=MAX).contains(&p.fields.reveal_order)
            || !text(&p.fields.description)
            || !p.metadata.is_object()
            || (!p.archived
                && (!link.active || event.archived || viewpoint.is_some_and(|c| c.archived)))
        {
            return Err(CORRUPT.into());
        }
    }
    let mut seen = HashSet::new();
    let mut pairs = HashSet::new();
    for r in &data.scene_characters {
        let link = character_links
            .get(&r.character_work_link_id)
            .ok_or(CORRUPT)?;
        let node = nodes.get(&r.node_id).ok_or(CORRUPT)?;
        let character = characters.get(&r.character_id).ok_or(CORRUPT)?;
        if !ids::valid_id(&r.id)
            || !seen.insert(&r.id)
            || !revision(r.revision)
            || link.character_id != r.character_id
            || link.work_id != r.work_id
            || node.work_id != r.work_id
            || !text(&r.description)
            || !r.metadata.is_object()
            || (!r.archived
                && (!link.active
                    || character.archived
                    || !pairs.insert((&r.node_id, &r.character_id))))
        {
            return Err(CORRUPT.into());
        }
    }
    let mut seen = HashSet::new();
    for p in &data.incident_profiles {
        let event = events.get(&p.event_id).ok_or(CORRUPT)?;
        let person = characters.get(&p.fields.protagonist_id).ok_or(CORRUPT)?;
        if !seen.insert(&p.event_id)
            || !revision(p.revision)
            || !p.metadata.is_object()
            || !incident_valid(&p.fields)
            || (!p.archived && (event.archived || person.archived))
        {
            return Err(CORRUPT.into());
        }
    }
    Ok(())
}
pub(super) fn incident_valid(fields: &IncidentFields) -> bool {
    ids::valid_id(&fields.protagonist_id)
        && [
            &fields.initial_equilibrium,
            &fields.disruption,
            &fields.new_desire,
            &fields.dramatic_question,
            &fields.initial_obstacle,
            &fields.life_change_description,
        ]
        .iter()
        .all(|s| text(s))
}
