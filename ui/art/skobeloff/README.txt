The Skobeloff palettes' own copies of the drawn pictures.

Every PNG here is the picture of the same name in ../icons (and ../headphones.png),
recoloured pixel by pixel by colour: pinks and the plum outlines became teal, lilacs
became mint, and yellow, cream, skin, blue, white and grey were left as they are.
ui/skobeloff.css swaps a picture for its twin while one of the two Skobeloff palettes
is on.

After adding or changing a picture in ../icons, make its twin again (PowerShell):
  tools\recolor-skobeloff.ps1 -Src ui\art\icons -Dst ui\art\skobeloff
and add its line to ui/skobeloff.css if the picture is new.
