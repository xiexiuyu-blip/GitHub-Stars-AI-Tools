-- 合成单账号。故意保留非默认字段、NULL、中文与多行原文；不读取配置或凭据。
INSERT INTO github_accounts(id,login,token_ref,avatar_url)
VALUES ('acct','fixture','test-reference','https://example.invalid/avatar');
INSERT INTO repositories(id,account_id,owner,name,full_name,description,language,topics_json,
    html_url,stars_count,forks_count,starred_at,pushed_at)
VALUES ('acct:42','acct','fox','tool','fox/tool','离线工具','Rust','["本机"]',
    'https://example.invalid/fox/tool',37,5,'2026-01-01','2026-03-01');
INSERT INTO annotations(repo_id,account_id,note_md,rating,read_status)
VALUES ('acct:42','acct','个人笔记
第二行',4,'in_use');
INSERT INTO tags(id,account_id,name,color) VALUES ('tag','acct','试过','#123456');
INSERT INTO repo_tags(repo_id,tag_id) VALUES ('acct:42','tag');
INSERT INTO repo_readmes(repo_id,raw_markdown,content_hash,source_path,fetched_at)
VALUES ('acct:42','# 原始 README','fixture-hash','docs/README.md','2026-03-01');
INSERT INTO repo_ai_documents(repo_id,summary_zh,readme_zh,keywords_json,suggested_tags_json,
    model,prompt_version,source_hash,input_tokens,output_tokens,generated_at,one_liner_zh,card_json)
VALUES ('acct:42','人工确认摘要','翻译正文','["关键词"]','["建议"]','fixture','v1',
    'fixture-hash',87,31,'2026-03-01','一句话','{"review_status":"confirmed"}');
INSERT INTO repo_embeddings(repo_id,source_kind,source_hash,model,model_version,dimensions,vector_json,generated_at)
VALUES ('acct:42','repository_knowledge','fixture-hash','fixture','1',2,'[0.2,0.8]','2026-03-01');
INSERT INTO inbox_items(id,account_id,original_url,normalized_url,title,item_type,repository_id,
    user_note,source_platform,source_context,captured_via,raw_excerpt)
VALUES ('post','acct','https://example.invalid/post','https://example.invalid/post','出处',
    'webpage','acct:42','推荐备注','forum','讨论','clipboard','保留原文');
INSERT INTO kg_edges(id,account_id,src_type,src_id,relation,dst_type,dst_id,confidence,origin,status)
VALUES ('edge','acct','inbox_item','post','mentions','repository','acct:42',0.75,'user','confirmed');
INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,model,input_tokens,output_tokens)
VALUES ('used','acct','repo_card','repository','acct:42','succeeded','fixture',700,300);
INSERT INTO ai_jobs(id,account_id,job_type,target_type,target_id,status,spend_authorized_until)
VALUES ('single','acct','repo_card','repository','acct:42','queued','2999-01-01');
INSERT INTO jobs(id,account_id,type,status,idempotency_key,payload_json) VALUES
    ('batch','acct','summarize','succeeded','spend-batch:v1:fixture','{"receipt":"保留","max":1200}'),
    ('member','acct','summarize','succeeded','spend-member:v1:fixture','{"repo":"acct:42","job":"single"}');
