program Main;

// TSupervisedChild.CreateRole (docs/spec/stdlib/Puy.Process/README.md 8.1): the supervisor
// starts parts of this program by role, and two of them talk over a named connection
// (`pipe:`), one listening and one dialing. A supervised part has no connection to its parent.

uses
  Puy.IO.Channels,
  Puy.Net.Transport,
  Puy.OS,
  Puy.Process,
  Puy.Workers,
  System.Generics.Collections,
  System.SysUtils;

procedure Report(const Text: string);
begin
  WriteLn(Text, ' (role ', TAppWorker.Role, ', args ', ParamCount, ', parent nil ',
    TAppWorker.Parent = nil, ')');
end;

begin
  if TAppWorker.Role = 'counter' then
  begin
    var Listener := TTransport.Listen(ParamStr(1));
    var Numbers := TRemoteChannel<Integer>.Create(Listener.AcceptStream(20000));
    Listener.Close;
    var Sum := 0;
    for var N in Numbers do
      Inc(Sum, N);
    Numbers.Send(Sum);
    Numbers.Close;
    Report('counter: sum ' + IntToStr(Sum));
    Exit;
  end;
  if TAppWorker.Role = 'sender' then
  begin
    // The counter may not listen yet: try again until it does.
    var Numbers: TRemoteChannel<Integer> := nil;
    for var Attempt := 1 to 200 do
      try
        Numbers := TRemoteChannel<Integer>.Create(TTransport.Dial(ParamStr(1)));
        Break;
      except
        on EInOutError do
          Sleep(50);
      end;
    for var I := 1 to 4 do
      Numbers.Send(I);
    Numbers.Close;
    Report('sender: counted ' + IntToStr(Numbers.Receive));
    Exit;
  end;

  var Address := 'pipe:puy-test-supervisor-role-' + IntToStr(GetProcessId);
  var Lines := TList<string>.Create;
  var S := TSupervisor.Create;
  var Roles: TArray<string> := ['counter', 'sender'];
  for var Role in Roles do
  begin
    var Child := TSupervisedChild.CreateRole(Role + '-1', Role, [Address]);
    Child.Restart := TRestartPolicy.Never;
    Child.Output := TChildOutput.Callback;
    Child.OnLine :=
      procedure(Name: string; IsStderr: Boolean; Line: string)
      begin
        Lines.Add(Name + ': ' + Line);
      end;
    S.Add(Child);
  end;
  S.Run;
  // The two parts write in any order.
  Lines.Sort;
  for var Line in Lines do
    WriteLn(Line);
  for var Info in S.Status do
    WriteLn(Info.Name, ' ', Info.LastExit.ToString);

  var Plain := TSupervisedChild.CreateRole('plain', 'plain');
  WriteLn(Plain.Name, ' ', Plain.Restart = TRestartPolicy.Always);
  Roles := ['', 'a.b'];
  for var Role in Roles do
    try
      TSupervisedChild.CreateRole('bad', Role);
    except
      on E: EArgumentException do
        WriteLn(E.ClassName, ': ', E.Message);
    end;
end.
