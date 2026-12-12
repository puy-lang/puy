program AuthorBreaks;
begin
  // A line break after an operator stays
  X := Alpha +
      Beta;
  // One before an operator moves after it
  Y := Alpha +
      Beta -
      Gamma;
  // Comments stay where they are written
  Z := Alpha + // why alpha
      Beta;
  W := Alpha // why alpha
      + Beta;
  // A line break where no line can break is dropped
  V := Settings.Value;
  U := Compute(1, 2);
end.
