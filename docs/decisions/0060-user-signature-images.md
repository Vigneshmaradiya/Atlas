# 0060: A signature image on printed documents (not a legal e-signature)

Status: accepted.

## Context

Printed purchase orders had blank "Prepared by" and "Authorised by" lines to sign by hand. People want the sheet to carry who prepared
and who approved it, with a signature, so a PDF can go out without printing and signing.

## Decision

1. **A signature is a picture.** A person may store one PNG or JPEG of their own signature (drawn on a canvas or uploaded), at most
   200 KB, on their profile page. The type is read from the file's first bytes, never from the header or the file name. It is optional,
   per user, per organisation (`user_signatures`, row-level security, composite `(tenant_id, user_id)` key). Setting and removing it
   writes an audit entry in the same transaction (`user.signature_set`, `user.signature_removed`; the image is not in the entry).
2. **Only you manage yours.** `PUT` and `DELETE /me/signature` act on the caller's own row and take no user id, so no permission is
   needed and nobody can set another person's. `GET /me/signature` returns only your own.
3. **The image is never listable.** There is no endpoint that returns a signature for a user id alone. The web gets it through the
   document: `GET /purchase-orders/{id}/signers` names the creator and the approvers recorded in that order's approval trail (with
   when, and whether each has a signature), and `GET /purchase-orders/{id}/signers/{user_id}/signature` returns the image only when
   that user is the creator or an approver of that order, else 404. Both need `purchase_order.read`. Under "Prepared by" the sheet
   prints the creator and creation date; under "Authorised by" each approver and decision date. Without an image the name and date
   alone are printed.
4. Purchase orders are covered first. Other documents join by giving the web their own signers endpoint with the same rule.

## What this is not

It is a scanned or drawn image, **not** a qualified or advanced electronic signature under eIDAS, the Indian IT Act or similar law. It
is not cryptographically bound to the document, proves nothing about who placed it, and anyone who can open a document can copy the
image from the printed sheet or the browser. The approval trail and audit log remain the record of who decided what; the image is a
convenience for the paper form. Where the law needs a qualified signature, use a signing service. A signature changed or removed
later changes how past documents print, because the sheet reads the current image and is not an archived copy.

## Consequences

- One small table and three self-service endpoints, plus two document endpoints per document type.
- Images are stored in the database (200 KB cap), beside the logo's precedent (ADR 0044).
- A person who leaves keeps their row until their user is removed; deactivation does not hide a signature on their documents.
