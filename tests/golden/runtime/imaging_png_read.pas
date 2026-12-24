program ImagingPngRead;

// Every type and depth of PNG, plain and interlaced, and the transparency of tRNS
// (docs/spec/stdlib/Puy.Imaging/Png.md 1). The files were made with ImageMagick and Pillow, and
// the pixels were checked against what ImageMagick reads from them.

uses
  Puy.Imaging,
  System.NetEncoding,
  System.SysUtils;

function Load(const Data: string): TPixelImage;
begin
  Result := TPixelImage.Decode(TNetEncoding.Base64.DecodeStringToBytes(Data));
end;

function Describe(const Img: TPixelImage): string;
begin
  Result := '';
  for var Y := 0 to Img.Height - 1 do
  begin
    Result := Result + sLineBreak + ' ';
    for var X := 0 to Img.Width - 1 do
    begin
      var C := Img.Colors[X, Y];
      Result := Result + Format(' %.2x%.2x%.2x%.2x', [C.R, C.G, C.B, C.A]);
    end;
  end;
end;

procedure Show(const Name, Data: string);
begin
  WriteLn(Name, ':', Describe(Load(Data)));
end;

procedure Check(const Name, Plain, Interlaced: string);
begin
  Show(Name, Plain);
  Assert(Describe(Load(Interlaced)) = Describe(Load(Plain)), Name + ' interlaced');
end;

begin
  Check(
    'gray 1',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAQAAAAClFBtIAAAAEklEQVQI12NgYOBgqGD4wfAD' +
        'AAZ6AnHY+P22AAAAAElFTkSuQmCC',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAQAAAAHSEyveAAAAGElEQVQI12NgAIIDQNzAkABm' +
        'HWDgYPgBACGGBCFxON++AAAAAElFTkSuQmCC'
  );
  Check(
    'gray 2',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAgAAAADitGGYAAAAF0lEQVQI12NgYGBgdGAIdWAI' +
        'a2BY1QAADIQC15Zm6hgAAAAASUVORK5CYII=',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAgAAAAGVs1EOAAAAGklEQVQI12NgAIIFQNzAEAIk' +
        'A4BsRgeGsAYAIR0DfBh4Mq0AAAAASUVORK5CYII='
  );
  Check(
    'gray 4',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFBAAAAABt9JQ4AAAAHElEQVQI12NgEDJgUHZNYAir' +
        'mMBQMWsDw+qzFwArbAZzpzB5ZAAAAABJRU5ErkJggg==',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFBAAAAAEa86SuAAAAI0lEQVQI12NgYDBgWMsgwHCA' +
        'IXwCAxNDBsNeBmXXBIaKWRsAQw8GRlI559QAAAAASUVORK5CYII='
  );
  Check(
    'gray 8',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAAAAACoBHk5AAAAJklEQVQI12Nk4OXl42XU5ePn' +
        '42fR5RcQEGDRFRQUFGTRFRIS/g8AHFEC62rnfv8AAAAASUVORK5CYII=',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAAAAAHfA0mvAAAALElEQVQI12NgYDBl2PKKQYrh' +
        'BmOUvAIjrzRLjALDsdeMunz8fPwsUYKCgoIAh7cGxAKFlwkAAAAASUVORK5CYII='
  );
  Check(
    'gray 16',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAAAAAD4lKV6AAAAQklEQVQI1wE3AMj/AaK74xWx' +
        'M1rxuuAEHdof6dS08dFNtwC0WzRIld3fKprkA9QFkKX7Zu/SDjcA0l+xDoj6IM2mNS3uHKdv' +
        '7i+9AAAAAElFTkSuQmCC',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAAAAAGPk5XsAAAASElEQVQI1wE9AML/AKK7AErU' +
        'A9JfPQYANgMCUvcBtFvhggUHAYXQCyQANEjfKgCxDiDNAb+VAg+YEygOFrcBLjKTsOVjC8QC' +
        'pGI5FCGzk1HZAAAAAElFTkSuQmCC'
  );
  Check(
    'rgb 8',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAIAAAACDbGyAAAAJElEQVQI12NkYGCwR0IsDPYM' +
        'DAyCcATnK0EQMt+YgcEYje8CAJ0RBAh232ApAAAAAElFTkSuQmCC',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAIAAAF1CoEkAAAAP0lEQVQI1z3CMQ2AQAwAwHvy' +
        'AsACFhDQpbo6Y+odIKkDAwmXA83Q2q7Y9D2UkiUFi6lOUnSufoYQjv9UOLm+L/XND7JSGQVW' +
        'AAAAAElFTkSuQmCC'
  );
  Check(
    'rgb 16',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAIAAABSnW3xAAAApklEQVQI1wGbAGT/A8mCkbfZ' +
        'Dh8+RL/iSRp/4+MXVgjVlAeXx9+2xFDeWgG3UdQkDEcn7+Ef3LlfK54rA1TiKUMy6RHkyTfE' +
        'YV8BCwvtuG7Ujj8lz+tNslCpeqeMZwQ1tLTv/QOqqa5aAydVucHzGbtl33z/t0gT1VmFqVVr' +
        '0KLyFDIhCY/SAwRJJsvPKLQG4MImXdRC08Oc+9wjl7Axf3Yk9J2wuvaaq0x1O2VBrQAAAABJ' +
        'RU5ErkJggg==',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAIAAAElml1nAAAArElEQVQI1wGhAF7/AMmCkbfZ' +
        'DgD50BiPOV0DdYD67FI3+WJFJrU/AFu+KfA+fgJjrEy+bDsACwvtuG7US5q7AQCtr6GaXmL2' +
        'A4N/jBpOUPT1YnKP3gQWy4ZtC9F9at4u/pYAe5fBEq/dD64ljSQvAbdR1CQMRyfv4R/cuV8r' +
        'nisDVOIpQzLpEeTJN8RhXwR1CVv5HjzxZtCLWMJfBP3yZbBwXO+c+WATZtmQHewXuUqn4qTZ' +
        'pgAAAABJRU5ErkJggg=='
  );
  Check(
    'palette 1',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAQMAAAC3obSmAAAABlBMVEU/PxGhoVCfUvgRAAAA' +
        'EklEQVQI12NgYJBgsGCoYKgAAAOqAUFDgXHLAAAAAElFTkSuQmCC',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAQMAAAHApoQwAAAABlBMVEU/PxGhoVCfUvgRAAAA' +
        'GElEQVQI12NgAAIHIG5gSACzDjBIMFQAABU2ArH/EoQpAAAAAElFTkSuQmCC'
  );
  Check(
    'palette 2',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAgMAAADwAc52AAAADFBMVEU/PxHWMizS0o0y1iz5' +
        '5zTLAAAAE0lEQVQI12NgdGAAIqYGhl8gBAASzgP54nr9nAAAAABJRU5ErkJggg==',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAgMAAAGHBv7gAAAADFBMVEU/PxHWMizS0o0y1iz5' +
        '5zTLAAAAH0lEQVQI12NgYHBgeMDAwNDAwMEgwKAAZDM6MPxqAAApSQR0Bl7gNwAAAABJRU5E' +
        'rkJggg=='
  );
  Check(
    'palette 4',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFBAMAAAB/QTvWAAAAKlBMVEUfHwR+HxG9Hxn8AADc' +
        'XlUffhF+fkT8fogfvRle3FXS0rsA/AB+/Ij8/BD2ie8oAAAAHElEQVQI12NgEDJgYBByYAhN' +
        'KWDomLWAYeepCwAjRgXTRq+tLQAAAABJRU5ErkJggg==',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFBAMAAAEIRgtAAAAAKlBMVEUfHwR+HxG9Hxn8AADc' +
        'XlUffhF+fkT8fogfvRle3FXS0rsA/AB+/Ij8/BD2ie8oAAAAI0lEQVQI12NgYDBg2MsgwHCA' +
        'IayAgYkhhGEWA4OQA0PHrAUAPcEFiBdckOEAAAAASUVORK5CYII='
  );
  Check(
    'palette 8',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAMAAAC6sdbXAAAANlBMVEUfHwR+HxG9Hxn8AAD8' +
        'P0QffhF+fkS9fmb8fogfvRl+vWa9vZn8vcwA/AA//ER+/Ii9/Mz8/BDj3CHcAAAAI0lEQVQI' +
        '12NgYGBkYmYAkSwMrKxs7BwMnJxc3DwMvHz8AoIABaQAqz94tkoAAAAASUVORK5CYII=',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAMAAAHNtuZBAAAANlBMVEUfHwR+HxG9Hxn8AAD8' +
        'P0QffhF+fkS9fmb8fogfvRl+vWa9vZn8vcwA/AA//ER+/Ii9/Mz8/BDj3CHcAAAAJ0lEQVQI' +
        '1wXBAQJAIBAAsHU5lJT+/1kbqncrljxvQl7mhxKH1vozfgqxAKuLD9kqAAAAAElFTkSuQmCC'
  );
  Check(
    'gray alpha 8',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAQAAAAnZu5uAAAAQElEQVQI12Nk+M/LyNvA58Eb' +
        'y6jbwOfBH8t3i5+RMUqV/5YAo0CDgAdjO4Ngg6CHYKzgLYYtJ46p3vj/muFVAwBmpRCE7XB4' +
        'KQAAAABJRU5ErkJggg==',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAQAAAFQYd74AAAASElEQVQI1wE9AML/AAD/ADUl' +
        'AbTINrgAGoAA2P8BWiUf2yDIAQ0AG8gEXP8ggQDGJesAAS2ADkgPXQ7aDwEEWoARABGjESYR' +
        '/1yvErFhGz9JAAAAAElFTkSuQmCC'
  );
  Check(
    'gray alpha 16',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAQAAAB39jItAAAAdElEQVQI1wFpAJb/AKK7Zu6F' +
        '0PY5NgPywpD0925K1GTHAb+VweMCD/cfmBOFUygOmxMWtyIwALRb+FQ0SOipld3NId8qJPaa' +
        '5PDxAC4ytQvB4nDWpkXY57EJ8Dyzrae1ANJfDryxDq8uiPrgSyDN+Z+mNQkoE3g1b09N9Y0A' +
        'AAAASUVORK5CYII=',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAQAAAEA8QK7AAAAeklEQVQI1wFvAJD/AKK7Zu4A' +
        'StRkxwPSXw68PQYCygA2A/LCAlL37okBtFv4VOGC1c0FByPQAYXQ9jkLJAE1ADRI6KnfKiT2' +
        'ALEOry4gzfmfAb+VweMCD/cfmBOFUygOmxMWtyIwAC4ytQvB4nDWpkXY57EJ8Dyzrae1hTkx' +
        'Tcsv8FoAAAAASUVORK5CYII='
  );
  Check(
    'rgba 8',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAYAAACNbyblAAAAUUlEQVQI1y3LMQ3DMBAAwBtM' +
        '4Cm8VAQG8EtohEpcgymM7uZgKpWaoR1vOPgWLp5v1odHUyaxiJMYxG7K64fc5CRXUzYxyUU/' +
        '6aMp/5qDvjnmDTBKFDWnEFNlAAAAAElFTkSuQmCC',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAYAAAH6aBZzAAAAX0lEQVQI1wXBsQ3CMBAAwLOU' +
        'AfAKkcICHuAbFyzBKq/QsQdL0KRPwQSwiiVzB9NgK4ZzuLwluxzPWaQt9V/qp8DBuch10h9i' +
        '9O0YH0XYQ72Feg/1G2pZpJ0V7UW70uYf6SUczkKFt80AAAAASUVORK5CYII='
  );
  Check(
    'rgba 16',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAYAAADd//qmAAAA2ElEQVQI1wHNADL/A8mCkbfZ' +
        'DmbuHz5Ev+JJw8Iaf+PjF1Z3pgjVlAeXx34N37bEUN5a6ZABt1HUJAxHweMn7+Ef3Ln3H18r' +
        'nisDVIVT4ilDMukRmxPkyTfEYV8iMAALC+24btT4VJlKEodZIeipS5q7AQCtzSGynvC1tJwk' +
        '9q+hml5i9vDxACxaLx0qg7ULHbf/zkAJcNZ8u7LApQTY5+wXoVyeZPA8/32m7FKwp7UBdYD6' +
        '7FI3DrwGF8cmXaahckPTtJz73DEdUUSw33p2GVQk9J0PuisQicWVZUbUrNFZAAAAAElFTkSu' +
        'QmCC',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFEAYAAAGq+MowAAAA3klEQVQI1wHTACz/AMmCkbfZ' +
        'DmbuAPnQGI85XWTHA3WA+uxSNw68+WJFJrU/AsoAW74p8D5+8sICY6xMvmw77okACwvtuG7U' +
        '+FRLmrsBAK3NIa+hml5i9vDxAYN/jBpOUPY5srUcZWi2ATUAmUoSh1kh6KmynvC1tJwk9gB7' +
        'l8ESr92vLg+uJY0kL/mfAbdR1CQMR8HjJ+/hH9y59x9fK54rA1SFU+IpQzLpEZsT5Mk3xGFf' +
        'IjAEdQlb+R489CjxZtCLWMK71F8E/fJlsJsRcFzvnPlgGFUTZtmQHeytTZxeZLEhePPuAAAA' +
        'AElFTkSuQmCC'
  );
  Show(
    'gray 1 with a transparent color',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFAQAAAAClFBtIAAAAAnRSTlMAAHaTzTgAAAASSURB' +
        'VHicY2BgkGBKYPjBxAAABYoBdW14xvkAAAAASUVORK5CYII='
  );
  Show(
    'gray 8 with a transparent color',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAAAAACoBHk5AAAAAnRSTlMAY6Io/doAAAAmSURB' +
        'VHicY2QQFhYWYlQVFRURZVEVZ9IWZ1GVlJCUZFGVlpL+CwAhsANMJWdPLQAAAABJRU5ErkJg' +
        'gg=='
  );
  Show(
    'rgb 8 with a transparent color',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFCAIAAAACDbGyAAAABnRSTlMAPwB+ACLG2Cx4AAAA' +
        'JElEQVR4nGNkYGCwR0IsDPYMDAyCcATnK0EQMt+YgcEYje8CAJ0RBAgYhM0PAAAAAElFTkSu' +
        'QmCC'
  );
  Show(
    'palette with opacities',
    'iVBORw0KGgoAAAANSUhEUgAAAAUAAAAFBAMAAAB/QTvWAAAAElBMVEW93Yi9fmYg3R4gfhG9' +
        'IBogIAQfg5VjAAAAA3RSTlMAgP/s97MYAAAAHElEQVR4nGMMff+HiYGBgeXevf8MSgwMTAwM' +
        'DABEdAUnF63YHAAAAABJRU5ErkJggg=='
  );

  // The second pixel differs only in the bits that 8 bits lose (made with Python's zlib)
  Show(
    'gray 16 with a transparent color',
    'iVBORw0KGgoAAAANSUhEUgAAAAMAAAABEAAAAABuG5crAAAAAnRSTlMSNC/TSV4AAAAPSURBVHicYxAyETIVMgEAArYA1BUczmYAAAAASUVORK5CYII='
  );
  Show(
    'rgb 16 with a transparent color',
    'iVBORw0KGgoAAAANSUhEUgAAAAMAAAABEAIAAADEEl+gAAAABnRSTlMD6AfQC7jGhhbdAAAAFElEQVR4nGNgfsF+gXsHmNwJYQMARVAHkZjwKXkAAAAASUVORK5CYII='
  );
end.
