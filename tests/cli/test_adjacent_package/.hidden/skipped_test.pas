unit skipped_test;

// Not collected: under `dist/`, a hidden directory or another package

interface

implementation

[Test]
procedure Fails;
begin
  Assert(False);
end;

end.
