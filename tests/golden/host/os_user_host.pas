// puy-test: test-fs
program OsUserHost;

// The fixed host supplies the process user and host name through Puy.OS.

uses
  Puy.OS;

begin
  var User: TUserInfo := GetCurrentUser;
  WriteLn(User.Name, ' ', User.UserId, ' ', User.GroupId, ' ', User.HomeDir, ' [', User.Sid, ']');
  WriteLn(GetUserName);
  WriteLn(GetHostName);
end.
