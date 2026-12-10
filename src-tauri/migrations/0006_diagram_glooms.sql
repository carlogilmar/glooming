-- A gloom has a type: prose you walk with ▷ Gloom, or a diagram you explore.
--
-- `kind` is 'text' or 'diagram', chosen when the gloom is named. Every gloom
-- written before this was prose, so the default makes them text without a
-- data migration.
--
-- `diagram` is the canvas, as JSON: nodes (a full reference, or a note's text),
-- their positions, sizes and marks, and the edges with their labels. NULL for a
-- text gloom. It holds what the prose column holds — references and your own
-- words — and never the code: a node resolves against the live source exactly
-- as a reference in prose does, and strikes itself through when it is gone.
-- Positions are the one thing in it that is not words. See mockup/diagrams.html.
ALTER TABLE docs ADD COLUMN kind TEXT NOT NULL DEFAULT 'text';
ALTER TABLE docs ADD COLUMN diagram TEXT;
