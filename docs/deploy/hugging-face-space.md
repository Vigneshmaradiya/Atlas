# A temporary demo on a Hugging Face Space

A stopgap that needs no machine of yours: a free Space runs Atlas in one container (ADR 0045), sleeps when nobody visits and starts again on the
next visit. **Everything is wiped at each restart; never put real data in it.** The free tier's limits (Hugging Face documents 2 vCPU, 16 GB
RAM, 50 GB non-persistent disk and sleep after 48 hours idle) were read from its documentation and are not verified here: look at the Space's
Settings page before you rely on them. The Oracle route in [oracle-always-free.md](oracle-always-free.md) stays the better home.

## Decide first

A Space holds the code it builds from. A **public** Space therefore publishes the source of Atlas. A **private** Space keeps it hidden but nobody
else can open the demo. `make-space.sh` leaves out `docs/operations/going-public.md` (it names the owner's e-mail address); the git history is not
included, so commit author addresses are not published either. Read the folder before you push. The repository is private today; making it public is your decision (`docs/operations/going-public.md`).

## Steps

1. Test the image on your own computer first (Docker running):
   `docker build -f deploy/hf-space/Dockerfile -t atlas-space .` (from a clean checkout; the folder `target/` makes the build context huge),
   then `docker run --rm -p 7860:7860 -e ATLAS_PUBLIC_URL=http://localhost:7860 atlas-space` and open http://localhost:7860.
   The demo data appears a few minutes after the start ("atlas-space: demo organisation ready" in the log).
2. `./scripts/make-space.sh ../atlas-space` assembles the folder. Nothing is pushed.
3. At huggingface.co create a Space: SDK **Docker**, hardware **CPU basic (free)**, visibility as you decided above.
4. In the folder: `git init`, `git add .`, `git commit -m "Atlas demo"`, `git remote add space <the Space's git URL>`, `git push space HEAD:main`
   (Hugging Face asks you for an access token with write permission: yours, typed by you, never pasted into chat).
5. Watch the Space's **Logs**. The first build compiles the Rust API from source and can take a long time.
6. Visit `https://<owner>-<space>.hf.space`. Check it with `./scripts/smoke.sh https://<owner>-<space>.hf.space`.

## Keeping it awake

A free Space sleeps after 48 hours without visitors and wakes on a visit, with the demo seeding again. To avoid sleeping, request the page from
somewhere that is always on (a free uptime monitor, or a scheduled GitHub Action) at least once a day. That does not prevent a restart when
Hugging Face updates or moves the Space: expect the demo data to come back a few minutes after one.
