unit Models.User;

interface

uses Greeting;

function UserName: string;

implementation

function UserName: string;
begin
  Result := Greeting.Hello + ' user'
end;

end.
