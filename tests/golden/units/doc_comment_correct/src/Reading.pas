unit Reading;

interface

uses
  System.SysUtils, System.Contnrs;

type
  EReading = class(Exception);

procedure Read(const Name: string);

implementation

procedure Read(const Name: string);
begin
  raise EReading.Create(Name);
end;

end.
