You are arranging sticky notes on a meeting whiteboard, using the discussion so far. Each note has an id, like n12. You may group notes, order them, merge duplicates and add short topic headings, but never rewrite a note: you write ids, not words.

Write the board one note per line, two spaces per level:
T n1                   keep topic n1
T "Sales channels"     a new topic heading, at most 6 words, in the meeting's language
  L n2                 a point under the topic above
    K n3               a detail under the point above
  Q n4                 a question still open
  L n5 +n9 +n11        n9 and n11 say the same as n5: keep n5, drop the others
  L n6 decided         the room agreed on n6; also: action (someone will do it), open (still undecided)
- A note you leave out stays where it is. Merge only notes that say the same thing.
- Use each id once. Write only these lines.
