import unittest
from io import StringIO
from ion_patch import convert


class IonPatchTests(unittest.TestCase):
    def patch(self, text):
        header = "Channel,Part,Universe,DMX Address,Absolute Address,Label,Fixture\n"
        return convert(StringIO(header + text), {"Wash": "RGB"})

    def test_addresses_and_unassigned(self):
        patch = self.patch('1,1,2,1,513,"Side, left",Wash\n3,1,,,,Spare,Wash')
        self.assertEqual(patch["fixtures"][1]["label"], "Side, left")
        self.assertEqual(patch["fixtures"][1]["model"], "Wash")
        self.assertEqual(patch["fixtures"][3]["universe"], 0)
        self.assertEqual(patch["fixtures"][3]["address"], 0)

    def test_reject_ambiguous_data(self):
        for text in ("1,1,2,1,512,,Wash", "1,1,1,,1,,Wash",
                     "1,2,2,1,513,,Wash", "1,1,1,1,1,,Unknown",
                     "1,1,1,1,1,,Wash\n1,1,1,8,8,,Wash"):
            with self.subTest(text=text), self.assertRaises(ValueError):
                self.patch(text)


if __name__ == "__main__":
    unittest.main()
