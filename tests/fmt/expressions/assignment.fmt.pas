program Assignment;
const
  Banner =
      'first line' + #10 +
      'second line';
  Limit = 10;
begin
  // The right side breaks inside first
  Message := Format('The first meeting starts in %d days and %d hours from now.', [Days, Hours]);
  // and after `:=` only when even its first line does not fit
  Message :=
      'a string literal that is far too long to fit on the line after the target of the assignment';
  // A line break written after `:=` stays
  Total :=
      First + Second;
  var Count := Length(Items) + Length(OtherItems) + Length(MoreItems) + Length(TheLastOfTheItems);
end.
