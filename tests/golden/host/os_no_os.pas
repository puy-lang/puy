// puy-test: no-fs
program OsNoOs;

// Without the host's `Os`, Puy.OS returns the fallback process, executable and identity values
// (spec/stdlib/Puy.OS/README.md).

uses
  Puy.OS;

begin
  WriteLn(GetProcessId, ' ', GetProcessorCount);
  WriteLn('[', GetExecutablePath, '] [', GetExecutablePath(True), ']');
  var User := GetCurrentUser;
  WriteLn('[', User.Name, '] ', User.UserId, ' ', User.GroupId, ' [', User.HomeDir, '] [', User.Sid, ']');
  WriteLn('[', GetUserName, ']');
  WriteLn('[', GetHostName, ']');
end.
