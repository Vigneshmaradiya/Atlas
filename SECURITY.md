# Security policy

## Reporting a vulnerability

> The repository is private for now, and GitHub's private reporting only exists on public repositories. Until it is
> public, contact the owner through their GitHub profile, [@Vigneshmaradiya](https://github.com/Vigneshmaradiya), and do not post details publicly. The process below applies from the day it is public.

Please **do not** open a public issue. Use GitHub's private reporting: the **Security** tab of this repository,
then **Report a vulnerability**. Include what you found, how to reproduce it, and the impact you expect.

We aim to acknowledge a report within 3 working days and to give a first assessment within 10. We will keep you
updated, agree a disclosure date with you, and credit you if you wish.

## Scope

Atlas is multi-tenant business software, so these matter most: cross-tenant data access, authentication or
permission bypass, injection, tampering with the audit log or stock ledger, and leaking secrets or personal data.

## Supported versions

Atlas is pre-release (0.x). Only the latest commit on `main` receives fixes. This table will be maintained once
releases exist.
