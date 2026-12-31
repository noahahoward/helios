#!/bin/bash
# Sets the rules on GitHub: everybody may open pull requests, only the owner may approve, merge, push and make releases.
#
#   scripts/protect-repo.sh --show     prints what it would send, changes nothing
#   scripts/protect-repo.sh            sets it. Run it right after the repository was made public
#
# GitHub offers these rules for private repositories only in paid plans. Running it again brings the rules back to this state.
# Needs gh, signed in as the owner. It never changes whether the repository is public.
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && git remote get-url origin | sed -E 's#^(https://github\.com/|git@github\.com:)##; s#\.git$##')
# 5 is GitHub's number for administrators of the repository. On a personal repository that is only the owner.
owner='[{"actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always"}]'

# "update" is what keeps merging to the owner, also when somebody else may write and has approved.
main_rules='{"name": "main belongs to the owner", "target": "branch", "enforcement": "active", "bypass_actors": '$owner',
  "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
  "rules": [{"type": "deletion"}, {"type": "non_fast_forward"}, {"type": "update"},
    {"type": "pull_request", "parameters": {"required_approving_review_count": 1, "require_code_owner_review": true,
      "dismiss_stale_reviews_on_push": true, "require_last_push_approval": false, "required_review_thread_resolution": false}}]}'
tag_rules='{"name": "releases belong to the owner", "target": "tag", "enforcement": "active", "bypass_actors": '$owner',
  "conditions": {"ref_name": {"include": ["~ALL"], "exclude": []}},
  "rules": [{"type": "creation"}, {"type": "update"}, {"type": "deletion"}]}'

if [ "${1:-}" = "--show" ]; then
  echo "$repo"; jq . <<< "$main_rules"; jq . <<< "$tag_rules"; exit 0
fi
[ $# -eq 0 ] || { sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 64; }
[ "$(gh api "repos/$repo" --jq .visibility)" = public ] || { echo "$repo is not public yet. GitHub takes these rules only then." >&2; exit 1; }

there=$(gh api "repos/$repo/rulesets" --jq '.[] | "\(.id) \(.name)"')
for rules in "$main_rules" "$tag_rules"; do
  name=$(jq -r .name <<< "$rules")
  id=$(awk -v name="$name" '{ id = $1; sub(/^[0-9]+ /, "") } $0 == name { print id; exit }' <<< "$there")
  if [ -n "$id" ]; then gh api -X PUT "repos/$repo/rulesets/$id" --input - <<< "$rules" > /dev/null
  else gh api -X POST "repos/$repo/rulesets" --input - <<< "$rules" > /dev/null; fi
  echo "set: $name"
done
# Programs that come with a stranger's pull request run on GitHub's computers only after the owner said yes.
gh api -X PUT "repos/$repo/actions/permissions/fork-pr-contributor-approval" -f approval_policy=all_external_contributors > /dev/null
echo "set: checks of strangers' pull requests wait for the owner"

# Whoever can write can also change the text and the files of a release. No rule stops that, so nobody else should have it.
others=$(gh api --paginate "repos/$repo/collaborators" --jq ".[] | select(.permissions.push and .login != \"${repo%%/*}\") | .login")
[ -z "$others" ] || { echo "WARNING: these people can write to $repo and could change releases:" >&2; echo "$others" >&2; exit 1; }
echo "Nobody but the owner can write to $repo."
