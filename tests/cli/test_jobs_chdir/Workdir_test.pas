// The working directory can only be changed by a test with one effective job.
unit Workdir_test;

interface

implementation

uses System.SysUtils;

[Test]
procedure ChangesDirectory;
begin
  Assert(SetCurrentDir('.'));
end;

[Test]
procedure Other;
begin
end;

end.
