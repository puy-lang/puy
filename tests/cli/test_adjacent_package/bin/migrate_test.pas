unit migrate_test;

// Sees the types (generic ones too), constants and routines of `migrate.pas`; its variables keep
// their initial values, as the main block does not run

interface

implementation

uses migrate;

[Test]
procedure UsesTheDeclarations;
var
  S: TStep;
begin
  S := Default(TStep);
  S.Name := 'first';
  Assert(S.Name = 'first');
  Assert(StepCount = 3);
  Assert(NextStep(StepCount) = 7);
end;

[Test]
procedure UsesTheGenericTypes;
var
  B: TBox<Integer>;
begin
  B := TBox<Integer>.Create(5);
  try
    Assert(B.Value = 5);
  finally
    B.Free;
  end;
end;

end.
