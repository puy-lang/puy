program A;
uses Puy.Resources;
begin
  for var Name in TResources.List do
    WriteLn(Name);
end.
