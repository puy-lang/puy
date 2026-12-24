// The routines of the script next to the test are measured; its statements do not run in a test
function Greeting(const Name: string): string;
begin
  if Name = '' then
    Exit('hello');
  Result := 'hello ' + Name;
end;

WriteLn(Greeting('you'));
