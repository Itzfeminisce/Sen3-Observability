# T7 ship
- New workflow .github/workflows/publish-image.yml: on push to main and on tags, build apps/server Dockerfile (with dashboard bundled, like docker-publish.yml) multi-arch, push ghcr.io/itzfeminisce/sen3:{latest,sha,tag} with GITHUB_TOKEN (packages: write). Pin actions by SHA like the existing workflows.
- Workflow deploy-site.yml: build apps/docs and `wrangler pages deploy` to project sen3 when secrets CLOUDFLARE_API_TOKEN and CLOUDFLARE_ACCOUNT_ID exist (skip cleanly otherwise). Read the latest Cloudflare Pages direct-upload docs. Disable the GitHub Pages deploy-docs.yml trigger.
