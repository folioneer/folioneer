-- SHX-010B / SHX-053 (#524) — on a spin-off's given side only, the percentage of the
-- original's cost the company published, in millionths of a percent (12.5 % is 12500000), or
-- NULL when none was given; NULL on every other transaction. A given side with no quantity is
-- what marks a spin-off.
ALTER TABLE transactions ADD COLUMN spin_off_percentage INTEGER;
