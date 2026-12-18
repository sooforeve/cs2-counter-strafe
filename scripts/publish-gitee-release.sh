#!/usr/bin/env bash
# Publish the already built portable package to a Gitee release (idempotent).
# Called by .github/workflows/release.yml after the tagged build and GitHub release succeed.
set -euo pipefail

tag="${1:?usage: publish-gitee-release.sh <tag> [artifact-dir]}"
artifact_dir="${2:-dist}"
: "${GITEE_TOKEN:?GITEE_TOKEN is required}"
owner="${GITEE_OWNER:-soforeve}"
repo="${GITEE_REPO:-cs2-counter-strafe}"
api="https://gitee.com/api/v5/repos/$owner/$repo"
git_url="https://gitee.com/$owner/$repo.git"
asset_zip="$artifact_dir/cs2-counter-strafe-${tag}-win-x64.zip"
checksum_file="$artifact_dir/SHA256SUMS.txt"

test -f "$asset_zip"
test -f "$checksum_file"

expected=$(awk 'NR == 1 { print $1 }' "$checksum_file" | tr 'A-F' 'a-f')
actual=$(sha256sum "$asset_zip" | awk '{ print $1 }')
if [[ "$expected" != "$actual" ]]; then
  echo "::error::Artifact SHA-256 does not match SHA256SUMS.txt"
  exit 1
fi
echo "Artifact verified: $asset_zip ($actual)"

# The reusable CI workflow lives on main; the refs mirror runs in parallel.
# Wait briefly until the tag exists on Gitee before creating the release.
tag_visible=0
for attempt in $(seq 1 40); do
  remote_ref=$(git ls-remote "$git_url" "refs/tags/$tag" | awk 'NR == 1 { print $1 }')
  if [[ -n "$remote_ref" ]]; then
    tag_visible=1
    echo "Gitee tag $tag -> $remote_ref"
    break
  fi
  echo "Waiting for tag $tag on Gitee ($attempt/40)..."
  sleep 3
done
if [[ "$tag_visible" -ne 1 ]]; then
  echo "::error::Gitee tag $tag did not become visible; check the refs mirror workflow"
  exit 1
fi

body="Automated mirror of the GitHub release: ${GITHUB_SERVER_URL:-https://github.com}/${GITHUB_REPOSITORY:-$owner/$repo}/releases/tag/$tag"
if [[ -n "${RELEASE_NOTES_FILE:-}" && -s "$RELEASE_NOTES_FILE" ]]; then
  body=$(cat "$RELEASE_NOTES_FILE")
fi
target=${GITHUB_SHA:-$remote_ref}
tmpdir=$(mktemp -d)
trap 'rm -rf "$tmpdir"' EXIT

curl -fsS -G "$api/releases" --data-urlencode "access_token=$GITEE_TOKEN" --data-urlencode page=1 --data-urlencode per_page=100 -o "$tmpdir/releases.json"
release_id=$(jq -r --arg tag "$tag" '.[] | select(.tag_name == $tag) | .id' "$tmpdir/releases.json" | awk 'NR == 1 { print }')

jq -n --arg token "$GITEE_TOKEN" --arg tag "$tag" --arg name "cs2-counter-strafe $tag" --arg body "$body" --arg target "$target" '{access_token:$token,tag_name:$tag,name:$name,body:$body,prerelease:false,target_commitish:$target}' > "$tmpdir/release-request.json"
if [[ -n "$release_id" ]]; then
  echo "Updating existing Gitee release $release_id for $tag"
  curl -fsS -X PATCH -H 'Content-Type: application/json' --data-binary @"$tmpdir/release-request.json" "$api/releases/$release_id" -o "$tmpdir/release-response.json"
else
  echo "Creating Gitee release for $tag"
  curl -fsS -X POST -H 'Content-Type: application/json' --data-binary @"$tmpdir/release-request.json" "$api/releases" -o "$tmpdir/release-response.json"
  release_id=$(jq -r '.id // empty' "$tmpdir/release-response.json")
  if [[ -z "$release_id" ]]; then
    echo "::error::Gitee did not return a release id"
    exit 1
  fi
fi

curl -fsS -G "$api/releases/$release_id/attach_files" --data-urlencode "access_token=$GITEE_TOKEN" -o "$tmpdir/attachments.json"
for file in "$asset_zip" "$checksum_file"; do
  asset_name=$(basename "$file")
  existing_id=$(jq -r --arg name "$asset_name" '.[]? | select(.name == $name) | .id' "$tmpdir/attachments.json" | awk 'NR == 1 { print }')
  if [[ -n "$existing_id" ]]; then
    echo "Gitee asset already attached: $asset_name (id $existing_id)"
    continue
  fi
  http_code=$(curl -sS -o "$tmpdir/upload-response.json" -w '%{http_code}' -X POST -F "access_token=$GITEE_TOKEN" -F "file=@$file" "$api/releases/$release_id/attach_files")
  uploaded_name=$(jq -r '.name // empty' "$tmpdir/upload-response.json" 2>/dev/null || true)
  if [[ "$http_code" != "201" || "$uploaded_name" != "$asset_name" ]]; then
    echo "::error::Uploading $asset_name failed (HTTP $http_code)"
    jq -r '.message // .error // .' "$tmpdir/upload-response.json" 2>/dev/null || true
    exit 1
  fi
  echo "Uploaded Gitee asset: $asset_name"
done

echo "Gitee release ready: https://gitee.com/$owner/$repo/releases/tag/$tag (id $release_id)"
