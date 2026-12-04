-- The active window is fixed when the row actually acts. Regrouping only changes
-- the membership of future windows. Cursor corrections restore the recorded set.
ALTER TABLE grimoria.combat_visits ADD COLUMN members uuid[] NOT NULL DEFAULT '{}';
