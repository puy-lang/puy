program CommentKept;
begin
  // A comment where no line can break keeps the statement as written
  V := Settings. // why
    Value;
  W := Settings. { why }
    Value;
end.
