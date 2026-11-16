
import sqlite3, unittest, uuid, pathlib
DDL = (pathlib.Path(__file__).resolve().parents[1] / "schema_vss_p0_baseline_retrieved_20261115.sql").read_text(encoding="utf-8")
def u(): return str(uuid.uuid4())

class VSSSchemaTests(unittest.TestCase):
 def setUp(self):
  self.c=sqlite3.connect(":memory:")
  self.c.execute("PRAGMA foreign_keys=ON")
  self.c.executescript(DDL)
  n=100
  self.p,self.w,self.t,self.l=u(),u(),u(),u()
  self.c.execute("INSERT INTO projects VALUES(?,?,?,?,?)",(self.p,"P",n,n,None))
  self.c.execute("INSERT INTO works VALUES(?,?,?,?,?,?,?)",(self.w,self.p,"W","novel",n,n,None))
  self.c.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,?,?,?)",(self.t,self.p,"T",n,n))
  self.c.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?,?,?,?,?,?)",(self.l,self.t,0,"root",n,n))
  self.nodes=[u(),u()]
  for idx,x in enumerate(self.nodes):
   self.c.execute("INSERT INTO story_nodes(id,work_id,template_id,level_id,title,sort_order,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?)",(x,self.w,self.t,self.l,"N",idx,n,n))
  self.v=[u(),u()]
  for x,node in zip(self.v,self.nodes):
   self.c.execute("INSERT INTO content_variants(id,node_id,name,created_at,updated_at) VALUES(?,?,?,?,?)",(x,node,"V",n,n))
  self.docs=[u(),u()]
  for x in self.docs:
   self.c.execute("INSERT INTO documents(id,work_id,title,created_at,updated_at) VALUES(?,?,?,?,?)",(x,self.w,"D",n,n))
  self.c.execute("INSERT INTO content_block_types(type_key,display_name,is_container,created_at,updated_at) VALUES('p','P',0,?,?)",(n,n))
  self.c.execute("INSERT INTO content_block_types(type_key,display_name,is_container,created_at,updated_at) VALUES('box','Box',1,?,?)",(n,n))
  self.c.commit()
 def tearDown(self):
  self.c.close()
 def block(self, origin, owner, typ='p', doc=None):
  x=u()
  self.c.execute("""INSERT INTO content_blocks
   (id,origin_variant_id,origin_document_id,owner_variant_id,owner_document_id,block_type,content_json,created_at,updated_at)
   VALUES(?,?,?,?,?,?,?,?,?)""",(x,origin,doc,owner,doc,typ,'{"text":"x"}',100,100))
  return x
 def item(self,v,b,mode='owned',parent=None,order=1):
  x=u()
  self.c.execute("""INSERT INTO content_variant_items
   (id,variant_id,content_block_id,parent_item_id,sort_order,inclusion_mode,created_at,updated_at)
   VALUES(?,?,?,?,?,?,?,?)""",(x,v,b,parent,order,mode,100,100))
  return x
 def test_01_same_variant_duplicate_block_rejected(self):
  b=self.block(self.v[0],self.v[0]); self.item(self.v[0],b)
  with self.assertRaises(sqlite3.IntegrityError): self.item(self.v[0],b,order=2)
 def test_02_cross_variant_parent_rejected(self):
  b=self.block(self.v[0],self.v[0],'box'); parent=self.item(self.v[0],b)
  child=self.block(self.v[1],self.v[1])
  with self.assertRaises(sqlite3.IntegrityError): self.item(self.v[1],child,parent=parent)
 def test_03_nested_containers_allowed_cycle_rejected(self):
  b1=self.block(self.v[0],self.v[0],'box'); i1=self.item(self.v[0],b1)
  b2=self.block(self.v[0],self.v[0],'box'); i2=self.item(self.v[0],b2,parent=i1)
  b3=self.block(self.v[0],self.v[0]); i3=self.item(self.v[0],b3,parent=i2)
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE content_variant_items SET parent_item_id=? WHERE id=?",(i3,i1))
 def test_04_reference_requires_other_variant_owner(self):
  b=self.block(self.v[0],self.v[0])
  self.item(self.v[1],b,'reference')
  with self.assertRaises(sqlite3.IntegrityError): self.item(self.v[0],b,'reference',order=2)
 def test_05_document_item_variant_mismatch_rejected(self):
  b=self.block(self.v[0],self.v[0]); vi=self.item(self.v[0],b)
  link=u()
  self.c.execute("INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at) VALUES(?,?,?,?,?,?)",(link,self.docs[0],self.nodes[1],self.v[1],100,100))
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("""INSERT INTO document_items(id,document_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?)""",(u(),self.docs[0],'variant_content',self.v[0],vi,link,1,100,100))
 def test_06_document_repeat_placement_allowed(self):
  b=self.block(self.v[0],self.v[0]); vi=self.item(self.v[0],b); link=u()
  self.c.execute("INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at) VALUES(?,?,?,?,?,?)",(link,self.docs[0],self.nodes[0],self.v[0],100,100))
  for order in (1,2):
   self.c.execute("""INSERT INTO document_items(id,document_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at) VALUES(?,?,?,?,?,?,?,?,?)""",(u(),self.docs[0],'variant_content',self.v[0],vi,link,order,100,100))
  self.assertEqual(self.c.execute("SELECT count(*) FROM document_items").fetchone()[0],2)
 def test_07_origin_immutable(self):
  b=self.block(self.v[0],self.v[0])
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE content_blocks SET origin_variant_id=? WHERE id=?",(self.v[1],b))
 def test_08_cow_new_identity_and_lineage(self):
  old=self.block(self.v[0],self.v[0]); self.item(self.v[0],old)
  ref=self.item(self.v[1],old,'reference')
  new=u()
  self.c.execute("""INSERT INTO content_blocks(id,origin_variant_id,owner_variant_id,block_type,content_json,created_at,updated_at)
   VALUES(?,?,?,?,?,?,?)""",(new,self.v[1],self.v[1],'p','{"text":"fork"}',100,100))
  self.c.execute("""INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at)
   VALUES(?,?,?,?,?,?)""",(u(),old,new,'copy_on_write_from',u(),100))
  self.c.execute("UPDATE content_variant_items SET content_block_id=?,inclusion_mode='owned' WHERE id=?",(new,ref))
  self.assertEqual(self.c.execute("SELECT origin_variant_id,owner_variant_id FROM content_blocks WHERE id=?",(new,)).fetchone(),(self.v[1],self.v[1]))
  self.assertEqual(self.c.execute("SELECT content_block_id FROM content_variant_items WHERE variant_id=?",(self.v[0],)).fetchone()[0],old)
 def test_09_lineage_cycle_rejected(self):
  a=self.block(self.v[0],self.v[0]); self.item(self.v[0],a)
  b=self.block(self.v[1],self.v[1]); self.item(self.v[1],b)
  def edge(x,y):
   self.c.execute("INSERT INTO content_block_relations(id,source_block_id,target_block_id,relation_type,operation_group_id,created_at) VALUES(?,?,?,?,?,?)",(u(),x,y,'copied_from',u(),100))
  edge(a,b)
  with self.assertRaises(sqlite3.IntegrityError): edge(b,a)
 def test_10_owner_migration_preserves_origin(self):
  b=self.block(self.v[0],self.v[0]); it=self.item(self.v[0],b)
  self.c.execute("UPDATE content_variant_items SET variant_id=? WHERE id=?",(self.v[1],it))
  self.assertEqual(self.c.execute("SELECT origin_variant_id,owner_variant_id FROM content_blocks WHERE id=?",(b,)).fetchone(),(self.v[0],self.v[1]))

 def test_13_owner_migration_blocked_while_external_reference_exists(self):
  b=self.block(self.v[0],self.v[0])
  owned=self.item(self.v[0],b,'owned')
  self.item(self.v[1],b,'reference')
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE content_variant_items SET variant_id=? WHERE id=?",(self.v[1],owned))


 def add_level(self, idx, name):
  lid=u()
  self.c.execute("""INSERT INTO structure_levels
   (id,template_id,level_index,level_name,created_at,updated_at)
   VALUES(?,?,?,?,100,100)""",(lid,self.t,idx,name))
  return lid
 def add_node(self, level, parent=None, order=0, work=None, template=None):
  nid=u()
  self.c.execute("""INSERT INTO story_nodes
   (id,work_id,template_id,level_id,parent_id,title,sort_order,created_at,updated_at)
   VALUES(?,?,?,?,?,?,?,?,?)""",(nid,work or self.w,template or self.t,level,parent,"child",order,100,100))
  return nid
 def test_13_parent_child_must_be_adjacent_levels(self):
  level2=self.add_level(2,"deep")
  with self.assertRaises(sqlite3.IntegrityError):
   self.add_node(level2,parent=self.nodes[0])
 def test_14_valid_adjacent_child_allowed(self):
  level1=self.add_level(1,"scene")
  child=self.add_node(level1,parent=self.nodes[0])
  self.assertIsNotNone(child)
 def test_15_node_cannot_be_attached_to_deleted_parent(self):
  self.c.execute("UPDATE story_nodes SET deleted_at=200 WHERE id=?",(self.nodes[0],))
  level1=self.add_level(1,"scene")
  with self.assertRaises(sqlite3.IntegrityError):
   self.add_node(level1,parent=self.nodes[0])
 def test_16_parent_level_change_cannot_invalidate_children(self):
  level1=self.add_level(1,"scene")
  self.add_node(level1,parent=self.nodes[0])
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE structure_levels SET level_index=2 WHERE id=?",(self.l,))
 def test_17_level_cannot_disable_children_when_children_exist(self):
  level1=self.add_level(1,"scene")
  self.add_node(level1,parent=self.nodes[0])
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE structure_levels SET allow_children=0,node_type='terminal' WHERE id=?",(self.l,))
 def test_18_parent_cannot_be_soft_deleted_before_children(self):
  level1=self.add_level(1,"scene")
  child=self.add_node(level1,parent=self.nodes[0])
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE story_nodes SET deleted_at=200 WHERE id=?",(self.nodes[0],))
  self.c.execute("UPDATE story_nodes SET deleted_at=200 WHERE id=?",(child,))
  self.c.execute("UPDATE story_nodes SET deleted_at=200 WHERE id=?",(self.nodes[0],))
 def test_19_node_work_template_project_consistency_on_update(self):
  p2,w2,t2,l2=u(),u(),u(),u()
  self.c.execute("INSERT INTO projects VALUES(?,?,?,?,?)",(p2,"P2",100,100,None))
  self.c.execute("INSERT INTO works VALUES(?,?,?,?,?,?,?)",(w2,p2,"W2","novel",100,100,None))
  self.c.execute("INSERT INTO structure_templates(id,project_id,name,created_at,updated_at) VALUES(?,?,?,?,?)",(t2,p2,"T2",100,100))
  self.c.execute("INSERT INTO structure_levels(id,template_id,level_index,level_name,created_at,updated_at) VALUES(?,?,?,?,?,?)",(l2,t2,0,"root",100,100))
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE story_nodes SET work_id=? WHERE id=?",(w2,self.nodes[0]))
 def test_20_node_cannot_be_reparented_under_deleted_parent(self):
  level1=self.add_level(1,"scene")
  other=self.add_node(level1,parent=self.nodes[1])
  self.c.execute("UPDATE story_nodes SET deleted_at=200 WHERE id=?",(self.nodes[0],))
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE story_nodes SET parent_id=? WHERE id=?",(self.nodes[0],other))


 def test_21_new_block_owner_must_match_initial_origin(self):
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("""INSERT INTO content_blocks
    (id,origin_variant_id,owner_variant_id,block_type,content_json,created_at,updated_at)
    VALUES(?,?,?,?,?,?,?)""",(u(),self.v[0],self.v[1],'p','{"x":1}',100,100))
 def test_22_node_cannot_parent_itself(self):
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE story_nodes SET parent_id=id WHERE id=?",(self.nodes[0],))


 def section(self, doc, parent=None, title="S"):
  sid=u()
  self.c.execute("""INSERT INTO document_sections
   (id,document_id,parent_section_id,title,created_at,updated_at)
   VALUES(?,?,?,?,100,100)""",(sid,doc,parent,title))
  return sid
 def variant_edge(self, source, target, typ="derived_from"):
  self.c.execute("""INSERT INTO variant_relations
   (id,source_variant_id,target_variant_id,relation_type,created_at)
   VALUES(?,?,?,?,100)""",(u(),source,target,typ))
 def test_23_document_sections_allow_nested_tree(self):
  a=self.section(self.docs[0]); b=self.section(self.docs[0],a); c=self.section(self.docs[0],b)
  self.assertIsNotNone(c)
 def test_24_document_section_update_cycle_rejected(self):
  a=self.section(self.docs[0]); b=self.section(self.docs[0],a); c=self.section(self.docs[0],b)
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE document_sections SET parent_section_id=? WHERE id=?",(c,a))
 def test_25_document_section_cross_document_parent_rejected(self):
  a=self.section(self.docs[0])
  with self.assertRaises(sqlite3.IntegrityError):
   self.section(self.docs[1],a)
 def test_26_variant_lineage_cycle_rejected(self):
  self.variant_edge(self.v[0],self.v[1],"derived_from")
  with self.assertRaises(sqlite3.IntegrityError):
   self.variant_edge(self.v[1],self.v[0],"copied_from")
 def test_27_variant_reference_relation_may_form_cycle(self):
  self.variant_edge(self.v[0],self.v[1],"references")
  self.variant_edge(self.v[1],self.v[0],"references")
  self.assertEqual(self.c.execute("SELECT count(*) FROM variant_relations WHERE relation_type='references'").fetchone()[0],2)
 def test_28_variant_lineage_update_cycle_rejected(self):
  self.variant_edge(self.v[0],self.v[1],"derived_from")
  self.variant_edge(self.v[1],self.v[0],"references")
  # Updating a non-lineage edge into a lineage edge that closes a cycle must fail.
  edge_id=self.c.execute("SELECT id FROM variant_relations WHERE relation_type='references'").fetchone()[0]
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE variant_relations SET relation_type='translated_from' WHERE id=?",(edge_id,))


 def test_29_story_node_order_swap_requires_staging(self):
  # Direct swap collides with the partial unique index.
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE story_nodes SET sort_order=1 WHERE id=?",(self.nodes[0],))
  # Failed statement is atomic; continue in the same transaction.
  offset=4
  self.c.execute("UPDATE story_nodes SET sort_order=sort_order+? WHERE id IN (?,?)",
                 (offset,self.nodes[0],self.nodes[1]))
  self.c.execute("UPDATE story_nodes SET sort_order=CASE id WHEN ? THEN 1 ELSE 0 END WHERE id IN (?,?)",
                 (self.nodes[0],self.nodes[0],self.nodes[1]))
  vals=self.c.execute("SELECT id,sort_order FROM story_nodes WHERE id IN (?,?) ORDER BY sort_order",
                      (self.nodes[0],self.nodes[1])).fetchall()
  self.assertEqual([v[0] for v in vals],[self.nodes[1],self.nodes[0]])
 def test_30_cvi_order_swap_requires_staging(self):
  b1=self.block(self.v[0],self.v[0]); i1=self.item(self.v[0],b1,order=0)
  b2=self.block(self.v[0],self.v[0]); i2=self.item(self.v[0],b2,order=1)
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("UPDATE content_variant_items SET sort_order=1 WHERE id=?",(i1,))
  self.c.execute("UPDATE content_variant_items SET sort_order=sort_order+10 WHERE id IN (?,?)",(i1,i2))
  self.c.execute("UPDATE content_variant_items SET sort_order=CASE id WHEN ? THEN 1 ELSE 0 END WHERE id IN (?,?)",(i1,i1,i2))
  self.assertEqual(self.c.execute("SELECT sort_order FROM content_variant_items WHERE id=?",(i1,)).fetchone()[0],1)
 def test_31_document_section_order_unique_per_document(self):
  self.section(self.docs[0],title="A")
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("""INSERT INTO document_sections(id,document_id,title,sort_order,created_at,updated_at)
    VALUES(?,?,?,0,100,100)""",(u(),self.docs[0],"duplicate"))


 def test_32_document_item_order_unique_within_document_scope(self):
  b=self.block(self.v[0],self.v[0]); vi=self.item(self.v[0],b)
  link=u()
  self.c.execute("INSERT INTO document_node_links(id,document_id,node_id,content_variant_id,created_at,updated_at) VALUES(?,?,?,?,100,100)",
                 (link,self.docs[0],self.nodes[0],self.v[0]))
  args=(self.docs[0],'variant_content',self.v[0],vi,link,4,100,100)
  self.c.execute("""INSERT INTO document_items(id,document_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at)
    VALUES(?,?,?,?,?,?,?,?,?)""",(u(),)+args)
  with self.assertRaises(sqlite3.IntegrityError):
   self.c.execute("""INSERT INTO document_items(id,document_id,item_type,variant_id,content_variant_item_id,document_node_link_id,sort_order,created_at,updated_at)
    VALUES(?,?,?,?,?,?,?,?,?)""",(u(),)+args)

 def test_11_soft_delete_in_use_block_rejected(self):
  b=self.block(self.v[0],self.v[0]); self.item(self.v[0],b)
  with self.assertRaises(sqlite3.IntegrityError): self.c.execute("UPDATE content_blocks SET deleted_at=200 WHERE id=?",(b,))
 def test_12_foreign_key_check_clean(self):
  self.assertEqual(self.c.execute("PRAGMA foreign_key_check").fetchall(),[])

if __name__=="__main__": unittest.main(verbosity=2)
