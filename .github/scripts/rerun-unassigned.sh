#!/usr/bin/env bash
# 実行機が割り当てられずに取り消されたジョブだけを再実行する。
#
# 使い方: rerun-unassigned.sh <run_id> <run_attempt>
#   環境変数 GH_REPO(owner/name)と GH_TOKEN が要る。DRY_RUN=1 なら判定だけして再実行しない。
#
# 再実行するのは、失敗・取り消しのジョブが全て次の条件に当たるときだけ:
#   - 実行機の名前が空で、実行した手順が 0 個
#   - 注釈に「not acquired by Runner」がある(GitHub が割り当てを諦めて取り消した印)
# 手順を実行して失敗したジョブ(テストの失敗など)や、新しい push で取り消されたジョブがあれば再実行しない。
set -euo pipefail

run_id="$1"
attempt="$2"
max_attempts="${MAX_ATTEMPTS:-3}"

if [ "$attempt" -ge "$max_attempts" ]; then
  echo "試行 $attempt 回目で上限($max_attempts 回)に達したので再実行しない"
  exit 0
fi

# 同じブランチ・タグで、この後に始まった実行があれば再実行しない(古い実行を再実行すると、
# ci.yml の concurrency で新しい実行が取り消される)
read -r workflow_id branch run_number < <(gh api "repos/$GH_REPO/actions/runs/$run_id" \
  --jq '"\(.workflow_id) \(.head_branch) \(.run_number)"')
latest=$(gh api "repos/$GH_REPO/actions/workflows/$workflow_id/runs?branch=$branch&per_page=1" \
  --jq '.workflow_runs[0].run_number')
if [ "$latest" != "$run_number" ]; then
  echo "$branch に新しい実行(#$latest)があるので、#$run_number は再実行しない"
  exit 0
fi

jobs=$(gh api --paginate "repos/$GH_REPO/actions/runs/$run_id/attempts/$attempt/jobs" \
  --jq '.jobs[] | select(.conclusion == "failure" or .conclusion == "cancelled")
        | "\(.id)|\(.runner_name // "")|\(.steps | length)|\(.name)"')
if [ -z "$jobs" ]; then
  echo "失敗・取り消しのジョブが無いので再実行しない"
  exit 0
fi

unassigned=0
# 区切りはタブでなく | にする(タブは連続すると1つとみなされ、空の実行機の名前が消える)
while IFS='|' read -r job_id runner steps name; do
  annotations=$(gh api "repos/$GH_REPO/check-runs/$job_id/annotations" --jq '.[].message')
  if [ -z "$runner" ] && [ "$steps" = 0 ] && grep -q 'not acquired by Runner' <<< "$annotations"; then
    echo "実行機が割り当てられなかった: $name"
    unassigned=$((unassigned + 1))
  else
    echo "実行機の割り当て以外の理由で失敗・取り消し: $name(実行機「$runner」、手順 $steps 個)"
    echo "再実行しない"
    exit 0
  fi
done <<< "$jobs"

echo "$unassigned 個のジョブを再実行する(試行 $((attempt + 1)) 回目)"
if [ "${DRY_RUN:-0}" = 1 ]; then
  echo "DRY_RUN なので再実行しない"
  exit 0
fi
gh run rerun "$run_id" --failed --repo "$GH_REPO"
