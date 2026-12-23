# Security Policy

## Supported Versions

Security fixes are applied to the latest commit on the `master` branch and the latest release tag.

## Reporting a Vulnerability

If you discover a security vulnerability in **Qubo** (such as authentication bypass, cross-user data leakage, XSS, path traversal, or share access bypass):

1. **Do not** open a public GitHub issue with exploit details.
2. Report it privately using GitHub's **Security Advisories** feature (`Security` → `Advisories` → `Report a vulnerability`) on the repository.
3. Include reproduction steps, affected endpoints/components, and potential impact.

We will acknowledge your report as soon as possible and coordinate a fix before public disclosure.

## Deployment Security Recommendations

- Always deploy Qubo behind HTTPS (e.g., via Caddy or Nginx) and set `COOKIE_SECURE=true` in `.env`.
- Keep `ALLOW_REGISTER=false` on public instances unless open registration is explicitly intended.
- Change the initial generated admin password immediately or set a strong `ADMIN_PASSWORD` in `.env` before first launch.
- Regularly back up `./data` (`app.db`, `uploads/`, and `drive/`).
