#!/usr/bin/env python3
"""Draft a stable version and release notes from local Git only (standard library)."""
import argparse
from dataclasses import dataclass, field
import json
from pathlib import Path
import re
import subprocess
import sys

STABLE = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\Z")
MECHANICAL = re.compile(r"^(format\b|rustfmt\b|prettier\b|style:|chore(?:\(format\))?:\s*(?:format|lint|style))", re.I)
IMPORTANT = re.compile(r"\b(security|vulnerab\w*|breaking|compatib\w*|migration|cve-\d+|permission|authorization|signing|checksum)\b|安全|漏洞|兼容|迁移|权限|签名", re.I)
NO_GIT_ENV = {"GIT_OPTIONAL_LOCKS": "0", "GIT_NO_REPLACE_OBJECTS": "1", "LC_ALL": "C"}


def git(repo, *args, input=None, check=True):
    import os
    return subprocess.run(
        ["git","-C",str(repo),*args], input=input, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, env={**os.environ,**NO_GIT_ENV}, check=check,
    )


def out(repo,*args):
    return git(repo,*args).stdout.decode("utf-8","replace").strip()


def revision(repo, ref):
    return out(repo,"rev-parse","--verify","--end-of-options",ref+"^{commit}")


def version(value):
    m=STABLE.fullmatch(value)
    if not m:
        raise ValueError(f"Not an ordinary stable x.y.z version: {value}")
    return tuple(map(int,m.groups()))


def increment(v):
    a,b,c=v
    if c!=9:
        return a,b,c+1
    return (a+1,0,0) if b==9 else (a,b+1,0)


def label(value):
    return ".".join(map(str,value))


def plan(repo, target_ref, from_ref, requested, baseline, prefix):
    if not re.fullmatch(r"[A-Za-z0-9._/-]*",prefix) or prefix.startswith("-"):
        raise ValueError("invalid tag prefix")
    target=revision(repo,target_ref)
    history=out(repo,"rev-list","--first-parent",target).splitlines()
    tags={}
    for tag in out(repo,"tag","--list").splitlines():
        if tag.startswith(prefix) and STABLE.fullmatch(tag[len(prefix):]):
            tags[version(tag[len(prefix):])]=(tag,revision(repo,"refs/tags/"+tag))
    current=[v for v,(_,sha) in tags.items() if sha==target]
    if len(current)>1:
        raise ValueError("multiple stable versions already identify this target")
    chosen=version(requested) if requested else (current[0] if current else None)
    if current and chosen!=current[0]:
        raise ValueError("target already has a different stable version; rerun without bumping")
    older=[(history.index(sha),v,tag,sha) for v,(tag,sha) in tags.items() if sha!=target and sha in history]
    nearest=min(older,default=None,key=lambda x:(x[0],tuple(-n for n in x[1])))
    base=revision(repo,from_ref) if from_ref else (nearest[3] if nearest else None)
    if base and (base==target or git(repo,"merge-base","--is-ancestor",base,target,check=False).returncode!=0):
        raise ValueError("--from must precede target and be its ancestor")
    associated=[v for v,(_,sha) in tags.items() if sha==base]
    if baseline and associated and version(baseline)!=max(associated):
        raise ValueError("--base-version disagrees with the tag on --from")
    base_version=version(baseline) if baseline else max(associated,default=nearest[1] if nearest else (0,0,0))
    chosen=chosen if chosen is not None else increment(base_version)
    if chosen<=base_version:
        raise ValueError("new version must be greater than baseline version")
    if chosen in tags and tags[chosen][1]!=target:
        raise ValueError("version already tags a different commit")
    if not current and tags and chosen<=max(tags):
        raise ValueError("new version must be greater than existing stable tags")
    return target,base,prefix+label(chosen),current!=[]


def names(repo,args):
    return {p.decode("utf-8","replace") for p in git(repo,*args).stdout.split(b"\0") if p}


def changed(repo, parent, sha, extra=()):
    options=("--no-ext-diff","--no-textconv","--no-renames",*extra,"--name-only","-z")
    return names(repo,("diff",*options,parent,sha,"--") if parent else
                 ("diff-tree","--root","-r","--no-commit-id",*options,sha,"--"))


def audience(path):
    path=path.replace("\\","/")
    name=path.rsplit("/",1)[-1].lower()
    if any(part.endswith("-notices") for part in path.split("/")[:-1]) or path.startswith(("docs/","doc/","licenses/",".agent/",".github/ISSUE_TEMPLATE/")) or (
        "/" not in path and re.match(r"^(readme|contributing|license|licence|changelog|changes)([.\-_]|$)",name)
    ):
        return "docs"
    if name in {"notices.py", "tests.rs", "test.py", "tests.py", "conftest.py"} or path.startswith((".github/workflows/","tests/","test/","ci/","qa/")) or any(
        part in ("tests","test","__tests__","testdata","fixtures") for part in path.split("/")[:-1]
    ) or re.search(r"(?:^test_|_test\.|\.tests?\.|\.spec\.)",name):
        return "tests/CI"
    return "product"


def license_header_only(repo,parent,sha,path):
    if not parent or not path.endswith((".rs",".c",".h",".cpp",".go",".java",".cs")):
        return False
    before=git(repo,"show",f"{parent}:{path}",check=False)
    after=git(repo,"show",f"{sha}:{path}",check=False)
    line,newline,rest=after.stdout.partition(b"\n")
    return (
        before.returncode==0 and after.returncode==0 and newline==b"\n"
        and rest==before.stdout
        and re.fullmatch(rb"// SPDX-License-Identifier: [A-Za-z0-9.+-]+\r?",line)
        is not None
    )


def safe_mechanical(repo,parent,sha,paths,subject):
    if not parent or not MECHANICAL.search(subject) or not paths:
        return False
    if any(not p.endswith((".rs",".c",".h",".cpp",".go",".java",".cs")) for p in paths):
        return False
    if changed(repo,parent,sha,("-w","--ignore-blank-lines")) & paths:
        return False
    # Whitespace can matter inside text literals or preprocessor directives.
    # Doubtful text fragments are retained for manual review.
    patch=git(repo,"diff","--no-ext-diff","--no-textconv","--unified=3",parent,sha,"--",*sorted(paths)).stdout
    for line in patch.splitlines():
        if line.startswith((b"---",b"+++")) or not line.startswith((b"+", b"-", b" ")):
            continue
        if re.search(rb"[\"'`#\\]|/\*|\*/",line[1:]):
            return False
    for path in paths:
        for ref in (parent,sha):
            data=git(repo,"show",f"{ref}:{path}",check=False).stdout
            if re.search(rb'r#*["]|"""|`|/\*',data):
                return False
    return True


def patch_id(repo, parent, sha, reverse=False):
    if not parent:
        return None
    options=["diff","--no-ext-diff","--no-textconv","--no-renames","--binary"]
    before,after=(sha,parent) if reverse else (parent,sha)
    patch=git(repo,*options,before,after,"--").stdout
    result=git(repo,"patch-id","--stable",input=patch).stdout.split()
    return result[0] if result else None


@dataclass
class Entry:
    sha:str
    parent:str|None
    subject:str
    body:str
    paths:set[str]
    merge:bool=False
    summaries:dict=field(default_factory=dict)


def custom_notes(filename):
    if not filename:
        return {}
    data=json.loads(Path(filename).read_text(encoding="utf-8"))
    if not isinstance(data,dict):
        raise ValueError("reviewed notes JSON must map full commit hashes to summaries")
    for key,item in data.items():
        if not re.fullmatch(r"[a-f0-9]{40,64}",key) or not isinstance(item,dict) or set(item)!={"en","zh-CN"}:
            raise ValueError("reviewed notes require full SHA and en / zh-CN strings")
        if any(not isinstance(x,str) or not x.strip() or len(x)>220 or len(x.splitlines())!=1 for x in item.values()):
            raise ValueError("reviewed bullets must be nonempty single lines up to 220 characters")
    return data


def clean_subject(subject):
    return re.sub(r"^(?:feat|fix|perf|refactor|style|docs|chore|test|ci|build|revert)(?:\([^)]+\))?!?:\s*","",subject,flags=re.I)


def sanitize(line):
    # Prevent commit bodies from becoming HTML, Markdown links, structure, or mentions.
    line=" ".join("".join(c for c in line if c.isprintable()).split())
    return re.sub(r"([\\<>&@\[\]*_`])",r"\\\1",line)[:400]


def collect(repo,target,base,overrides):
    commits=out(repo,"rev-list","--topo-order","--reverse",target,*(["^"+base] if base else [])).splitlines()
    net=changed(repo,base,target) if base else names(repo,("ls-tree","-r","--name-only","-z",target))
    entries={}
    review=[]
    for sha in commits:
        parents=out(repo,"rev-list","--parents","-n","1",sha).split()[1:]
        parent=parents[0] if parents else None
        msg=out(repo,"show","-s","--format=%B",sha)
        subject,_,body=msg.partition("\n")
        summaries={}
        for key,lang in [("en","en"),("zh-CN","zh-CN")]:
            hits=re.findall(rf"^Release-note-{key}:\s*([^\r\n]+)$",body,re.I|re.M)
            if len(hits)==1 and 0<len(hits[0].strip())<=220:
                summaries[lang]=hits[0].strip()
        if sha in overrides:
            summaries=overrides[sha]
        entries[sha]=Entry(sha,parent,subject,body,changed(repo,parent,sha),len(parents)>1,summaries)
    if set(overrides)-set(entries):
        raise ValueError("review introduces a hash outside the requested commit range")
    reversed_shas=set()
    for e in entries.values():
        match=re.search(r"^This reverts commit ([a-f0-9]{40,64})[.]?$",e.body,re.M)
        if match and match[1] in entries and match[1] not in reversed_shas:
            old=entries[match[1]]
            pid=patch_id(repo,old.parent,old.sha,reverse=True)
            if pid and pid==patch_id(repo,e.parent,e.sha) and not (e.summaries or old.summaries):
                reversed_shas.update((old.sha,e.sha))
                review.append((e.sha,"Reverted pair",e.subject))
    candidates=[]
    seen=set()
    seen_patches=set()
    for e in entries.values():
        if e.sha in reversed_shas:
            continue
        surviving=e.paths & net
        product={
            p for p in surviving
            if audience(p)=="product" and not license_header_only(repo,e.parent,e.sha,p)
        }
        important=bool(IMPORTANT.search(e.subject) or "BREAKING CHANGE:" in e.body)
        if not surviving and e.paths and not e.summaries:
            review.append((e.sha,"No surviving paths",e.subject))
            continue
        if not product and not e.summaries:
            reason="Maintenance only" if surviving else "No changes"
            if important:
                reason += "; review possible security/compatibility disclosure"
            review.append((e.sha,reason,e.subject))
            continue
        if e.merge and not e.summaries:
            auto_merge=git(repo,"show","--remerge-diff","--format=",e.sha,"--",check=False)
            if auto_merge.returncode==0 and not auto_merge.stdout:
                review.append((e.sha,"Merge; branch commits considered separately",e.subject))
                continue
            review.append((e.sha,"Merge resolution: review manually",e.subject))
        elif not e.summaries and not important and safe_mechanical(repo,e.parent,e.sha,product,e.subject):
            review.append((e.sha,"Whitespace-only mechanical change",e.subject))
            continue
        en=e.summaries.get("en")
        zh=e.summaries.get("zh-CN")
        if not en:
            if MECHANICAL.search(e.subject) and product:
                en="Product code changed; summarize the user-visible behavior after reviewing the diff."
                review.append((e.sha,"Mixed mechanical subject; inspect effective product diff",e.subject))
            else:
                en=clean_subject(e.subject)
        if not zh:
            zh="待核对中文：" + en
            review.append((e.sha,"Missing Chinese release-note trailer/override",e.subject))
        if important:
            review.append((e.sha,"Security/compatibility: validate impact and wording",e.subject))
        pid=patch_id(repo,e.parent,e.sha)
        pair=(en.casefold(),zh.casefold())
        if pair in seen or (pid is not None and pid in seen_patches):
            review.append((e.sha,"Duplicate release effect",e.subject))
            continue
        seen.add(pair)
        if pid is not None:
            seen_patches.add(pid)
        candidates.append((en,zh,e.sha))
    return candidates,review


def main(argv=None):
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("--repo",type=Path,default=Path.cwd())
    p.add_argument("--target",default="HEAD")
    p.add_argument("--from",dest="from_ref",help="exclusive baseline commit; otherwise previous stable tag")
    p.add_argument("--base-version",help="previous version when the baseline is an untagged commit")
    p.add_argument("--version",help="explicit stable release version")
    p.add_argument("--tag-prefix",default="v")
    p.add_argument("--notes",help="JSON keyed by full commit IDs with reviewed en and zh-CN bullets")
    p.add_argument("--output",type=Path,required=True,help="new directory (never overwritten)")
    a=p.parse_args(argv)
    try:
        target,base,tag,reuse=plan(a.repo,a.target,a.from_ref,a.version,a.base_version,a.tag_prefix)
        candidates,review=collect(a.repo,target,base,custom_notes(a.notes))
        files={}
        for lang,index,title,empty in [
            ("en",0,"What’s changed","No user-facing changes identified automatically. Review the diff."),
            ("zh-CN",1,"更新内容","未自动识别到面向用户的变更，请复核差异。"),
        ]:
            items=[f"- {sanitize(row[index])}" for row in candidates] or [f"- {empty}"]
            files[f"CHANGELOG.{lang}.md"]="\n".join([f"# {tag} · {'Draft' if index==0 else '草稿'}","",f"## {title}","",*items,""])
        files["REVIEW.md"]="\n".join([
            f"# Release review: {tag}","",f"- Target: `{target}`",
            f"- Baseline: `{base or '(initial history)'}`",
            f"- Existing version reused: {'yes' if reuse else 'no'}","",
            "Review actual changes, translations, compatibility/security notes, exact CI SHA, artifacts and signatures.","",
            *[f"- `{sha[:12]}` {reason}: {sanitize(subject)}" for sha,reason,subject in review],
            "", "## Included commits", "",
            *[f"- `{sha[:12]}` {sanitize(en)}" for en,_,sha in candidates],
            ""
        ])
        a.output.mkdir()
        for name,content in files.items():
            (a.output/name).write_text(content,encoding="utf-8")
        print(f"{tag} {target} {len(candidates)} candidate notes")
        return 0
    except (ValueError, OSError, subprocess.CalledProcessError) as e:
        print(f"Release draft failed: {e}",file=sys.stderr)
        return 2


if __name__=="__main__":
    raise SystemExit(main())
