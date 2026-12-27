"""Take the game's saves out of a memory card image, as the file the PC version uses.
card.py card.mcd games.sav           (out of the card)"""
import sys
NAME = b"BASLUS-00061SVTSTRKE"
def find(card):
    for k in range(1, 16):
        entry = card[k * 128:k * 128 + 128]
        if entry[0] == 0x51 and entry[10:].split(b"\0")[0] == NAME: return k * 0x2000
    sys.exit("no Soviet Strike games on this card")
if __name__ == "__main__":
    card = open(sys.argv[1], "rb").read()
    at = find(card)
    open(sys.argv[2], "wb").write(card[at:at + 0x700])
