unit Acme.Kit;

interface

function Shout(const S: string): string;

implementation

uses
  System.SysUtils;

function Shout(const S: string): string;
begin
  Result := UpperCase(S) + '!';
end;

end.
