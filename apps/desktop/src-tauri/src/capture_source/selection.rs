//! 桌面端选择只在写入事务内生效。原始文字只用于校验，选择「只放所选链接」时只留下出处标识。
use super::*;
use crate::capture_match::{batch_id, classify, Match};
use std::collections::BTreeMap;
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Selection {
    pub account_id: String,
    pub links_only: bool,
    pub stamps: BTreeMap<String, String>,
}
#[derive(Default, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Report {
    pub added: usize,
    pub appended: usize,
}

pub(super) struct Pick {
    pub link: ExtractedLink,
    pub m: Match,
}

pub(super) fn check(
    c: &Connection,
    input: &SourceInput,
    a: &str,
    post: &str,
) -> Result<Vec<Pick>, String> {
    let Some(request) = &input.selection else {
        return Ok(vec![]);
    };
    if request.account_id != a
        || request.stamps.len() > MAX_SOURCE_LINKS
        || (request.links_only && request.stamps.is_empty())
    {
        return Err("请核对账号和已选项目后重新预览。".into());
    }
    let mut picks = vec![];
    let mut seen = HashSet::new();
    let source = input.source_url.as_deref().and_then(source_url_link);
    let single = source_url_link(&input.text);
    for link in crate::capture::extract_capture_batch_links(&input.text) {
        let Some(stamp) = request.stamps.get(&link.normalized_url) else {
            continue;
        };
        if source
            .as_ref()
            .is_some_and(|s| crate::capture_match::same_link(s, &link))
            && !single
                .as_ref()
                .is_some_and(|s| request.links_only && crate::capture_match::same_link(s, &link))
        {
            return Err("原帖不能重复作为候选，请重新预览。".into());
        }
        let m = classify(c, Some(a), &link, post, None)?;
        if !m.selectable()
            || m.stamp() != *stamp
            || !seen.insert(crate::local_captures::candidates::target(link.clone()).id)
        {
            return Err("已有记录发生变化，请重新预览。".into());
        }
        picks.push(Pick { link, m });
    }
    if picks.len() != request.stamps.len() {
        return Err("候选已变化，请重新勾选。".into());
    }
    Ok(picks)
}

pub(super) fn direct(
    c: &Connection,
    a: &str,
    picks: &[Pick],
    post: &str,
    context: &str,
) -> Result<String, String> {
    let batch = batch_id(a, post);
    c.execute("INSERT INTO capture_batches(id,account_id,raw_text_hash,source_context,url_count,github_repo_count)
   VALUES(?1,?2,?1,?3,?4,?5) ON CONFLICT(id) DO NOTHING",params![batch,a,context,picks.len(),
   picks.iter().filter(|p|p.link.kind=="github_repo").count()]).map_err(write_error)?;
    let mut first = None;
    for pick in picks {
        let id = link_id("capture", a, &pick.link.normalized_url);
        insert_inbox_link(
            c,
            &id,
            a,
            &pick.link,
            context,
            "paste_batch",
            Some((&batch, "")),
        )?;
        first.get_or_insert(id);
    }
    first.ok_or_else(|| "请勾选项目".into())
}

pub(super) fn attach(
    c: &Connection,
    a: &str,
    id: &str,
    pick: &Pick,
) -> Result<(usize, usize), String> {
    let link = &pick.link;
    let mut created = 0;
    if pick.m.library_id.is_none() && capture_link_status(c, a, link)? == CaptureLinkStatus::New {
        let item = link_id("capture", a, &link.normalized_url);
        insert_inbox_link(c, &item, a, link, "", "paste_batch", None)?;
        created = 1;
    }
    let mut target = pick
        .m
        .library_id
        .clone()
        .filter(|id| crate::repository_snapshot::github_id(a, id).is_some());
    let mut review = false;
    if let Some(name) = crate::repository_snapshot::github_name(&link.normalized_url) {
        let (repo,count,historical):(Option<String>,i64,bool)=c.query_row(
      "SELECT min(id),count(*),EXISTS(SELECT 1 FROM repository_renames WHERE account_id=?1 AND old_name=?2)
       FROM repositories WHERE account_id=?1 AND full_name=?2 COLLATE NOCASE AND sync_status='active' AND github_repository_id IS NOT NULL",
       params![a,name],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).map_err(read_error)?;
        if count == 1 {
            target = repo;
        } else {
            review = target.is_none() && (count > 1 || historical);
        }
    }
    let linked = c
        .execute(
            "INSERT INTO capture_source_links(source_id,target_url,repository_id,needs_review)
   VALUES (?1,?2,?3,?4) ON CONFLICT(source_id,target_url) DO NOTHING",
            params![id, link.normalized_url, target, review],
        )
        .map_err(write_error)?;
    Ok((created, linked))
}
