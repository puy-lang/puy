// puy-test: native-only, test-child
program ProcessUser;

// Names are validated by the builder and resolved at spawn. IDs require privileges.
uses
  System.SysUtils, Puy.IO, Puy.Process;

procedure CheckName(const Command: TCommand; const Name: string);
begin
  try
    Command.User(Name);
    WriteLn(False);
  except
    on E: EArgumentException do WriteLn(E.ClassName, ': ', E.Message);
  end;
end;

begin
  var ProgramName := GetEnvironmentVariable('PUY_TEST_CHILD');
  var Command := TCommand.Create(ProgramName).Arg('exit=0');
  var StartMessage := 'cannot start `' + ProgramName + '`: ';
  var WindowsMessage := StartMessage + 'running the child as another user is not supported on Windows';
  CheckName(Command, '');
  CheckName(Command, 'a'#0'b');
  try
    Command.UserId(65534, 65534).User('puy-no-such-user').Status;
    WriteLn(False);
  except
    on E: EInOutError do WriteLn((E.ClassName = 'EInOutError') and
      (E.ErrorKind = TIOErrorKind.ekNotFound) and
      (E.Message = StartMessage + 'user `puy-no-such-user` not found'));
    on E: ENotSupportedException do WriteLn(E.Message = WindowsMessage);
  end;
  try
    WriteLn(Command.UserId(65534, 65534).Status.Success);
  except
    on E: EInOutError do WriteLn((E.ClassName = 'EInOutError') and
      (E.ErrorKind = TIOErrorKind.ekPermissionDenied) and
      (E.Message = StartMessage + 'permission denied'));
    on E: ENotSupportedException do WriteLn(E.Message = WindowsMessage);
  end;
end.
