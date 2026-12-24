unit Drawing;

interface

procedure Draw;

implementation

uses
  System.SysUtils;

type
  EPen = class(Exception);

procedure Draw;
begin
  raise EPen.Create('no pen');
end;

end.
