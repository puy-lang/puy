program Comments; // after the heading
// before the block
begin // after begin
  A; // after a statement
  B; { block } // two after a statement
  X := { inside } 1;
  // own line, indented with the next statement
  C;
  { a comment
      over lines keeps
    its lines }
  D;
  if A then // after then
    B
    // before else, indented as the end of the then part
  else
    C;
  // the last line of the block
end.
// after the end
