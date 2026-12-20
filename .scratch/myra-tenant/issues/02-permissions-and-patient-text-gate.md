# 02 Tenant permissions applied: patient-text gate and WhatsApp mode switches
Status: ready-for-agent
Blocked by: 01
Spec stories: 6, 10, 12, 33, 34

## What
Permissions from tenant settings reach the engine. With `patient_text` off, WhatsApp Web and Kommo chat text is withheld from the model like private input, and every WhatsApp mode refuses with a plain sentence. Each WhatsApp mode flag switches its mode. Notes from settings reach the planner as tenant context.

## Acceptance
- [ ] Engine tests: patient_text off withholds and refuses; on passes; mode flags respected.
- [ ] Existing protections unchanged (password fields, private windows, secrets): existing tests green.
