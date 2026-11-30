// The job count is capped by selected executable tests, excluding [Skip].
unit Jobs_test;

interface

implementation

[Test]
procedure One;
begin
end;

[Test]
procedure Two;
begin
end;

[Skip('not run')]
[Test]
procedure OneSkipped;
begin
end;

end.
