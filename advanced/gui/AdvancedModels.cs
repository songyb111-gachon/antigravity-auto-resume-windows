// ADVANCED-EDITION-CODE: in the advanced edition's window, never the standard one's.
//
// Antigravity Auto Resume - the models Continue with another model when a limit is reached goes on with (0.1.2).
//
// pool_switch's column has a Models card in every state, so a model can be picked before the feature is turned on: one
// drop-down for a stop of Gemini's quota, with Claude's and GPT's models, and one for the other way round. The picks are the
// bridge's (advanced-models, from this edition's own state). Which models there are is asked of Antigravity's agy once the
// card is shown (advanced-models with `list`, about five seconds, no quota) and kept for ten minutes; meanwhile the card
// says that it reads them. A model picked earlier that is not offered any more stays, marked, until another is picked.
//
// C# 5 (the in-box compiler), as the rest of the window.

using System;
using System.Collections.Generic;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    internal sealed partial class SettingsForm
    {
        private const string PoolSwitchId = "pool_switch";
        // The quota gone on in, in the order the drop-downs stand: a stop of Gemini's first.
        private static readonly string[] ModelPools = { "claude_gpt", "gemini" };

        // advanced-models' last answer with the picks, or null where it was not read or the read failed.
        private Dictionary<string, object> advancedModels;
        // The models offered in each quota, as agy last listed them, and when; null while they were never read.
        private Dictionary<string, object> modelsOffered;
        private DateTime modelsOfferedAt;
        private bool modelsAsking, modelsUnread;
        private readonly List<SoftCombo> modelChoices = new List<SoftCombo>();
        private Button modelsAgain;

        /// What the Models card is built from, for ShowAdvancedDetail to build it again only when it changed.
        private string ModelsShown(Dictionary<string, object> item)
        {
            if (item == null || Str(item, "id") != PoolSwitchId) return "";
            return AdvancedWritten(advancedModels) + "|" + AdvancedWritten(modelsOffered) + "|" + modelsAsking + "|" + modelsUnread;
        }

        /// The picks read and shown, then `done`; then, by itself, which models there are.
        private void ReadModels(MethodInvoker done)
        {
            AdvancedCall("advanced-models", "{\"list\":false}", false, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                advancedModels = AdvancedDone(result) ? result : null;
                ShowAdvancedDetail();
                if (done != null) done();
                if (advancedModels != null && (modelsOffered == null || DateTime.UtcNow - modelsOfferedAt > TimeSpan.FromMinutes(10)))
                    ListModels();
            });
        }

        private void ListModels()
        {
            if (modelsAsking) return;
            modelsAsking = true;
            ShowAdvancedDetail();
            AdvancedCall("advanced-models", "{\"list\":true}", false, delegate(Dictionary<string, object> reply)
            {
                modelsAsking = false;
                Dictionary<string, object> offered = Map(AdvancedResult(reply), "models");
                modelsUnread = offered == null;
                if (offered != null)
                {
                    modelsOffered = offered;
                    modelsOfferedAt = DateTime.UtcNow;
                }
                ShowAdvancedDetail();
            });
        }

        private void ForgetModelsCard()
        {
            modelChoices.Clear();
            modelsAgain = null;
        }

        /// The card: a drop-down for each quota, what the reading of the models says, and that nothing is picked.
        private void BuildModels(Dictionary<string, object> item)
        {
            ForgetModelsCard();
            if (Str(item, "id") != PoolSwitchId || advancedModels == null) return;
            TableLayoutPanel card = NewGroup(Word("page.models", "Models"), advancedStack);
            Dictionary<string, object> picked = Map(advancedModels, "picked");
            bool any = false;
            foreach (string pool in ModelPools)
            {
                string model = Str(picked, pool);
                any |= !string.IsNullOrEmpty(model);
                string label = pool == "gemini"
                    ? Word("page.models.to_gemini", "When the quota of Claude and GPT is used up")
                    : Word("page.models.to_claude_gpt", "When Gemini's quota is used up");
                card.Controls.Add(NewRow(label, ModelChoiceFor(pool, model, label)));
            }
            if (modelsAsking)
                card.Controls.Add(HelpText(Word("page.models.asking", "Reading which models Antigravity offers...")));
            else if (modelsUnread)
            {
                card.Controls.Add(HelpText(Word("page.models.unread", "The models could not be read: Antigravity's command line, agy, gave no answer.")));
                modelsAgain = CardButton(card, Word("page.models.again", "Read them again"), delegate { ListModels(); });
            }
            if (!any && Standing(item))
            {
                Label nothing = HelpText(Word("page.models.nothing", "No model is picked, so this feature does nothing yet."));
                nothing.ForeColor = Accent;
                card.Controls.Add(nothing);
            }
        }

        /// One quota's drop-down: no model, each one offered by the name Antigravity shows, and the one picked where it is not
        /// among them.
        private SoftCombo ModelChoiceFor(string pool, string model, string label)
        {
            var combo = new SoftCombo();
            combo.Width = Px(230);
            IgnoreWheel(combo);
            combo.AccessibleName = label;
            combo.Tag = pool;
            List<object> offered = Items(modelsOffered, pool);
            int index = string.IsNullOrEmpty(model) ? 0 : -1;
            choiceFilling = true;
            try
            {
                combo.Items.Add(new Choice("", Word("page.models.none", "Wait for the reset")));
                foreach (object entry in offered ?? new List<object>())
                {
                    var each = entry as Dictionary<string, object>;
                    string id = Str(each, "id");
                    if (id == null) continue;
                    if (id == model) index = combo.Items.Count;
                    combo.Items.Add(new Choice(id, Str(each, "name") ?? id));
                }
                if (index < 0)
                {
                    index = combo.Items.Count;
                    combo.Items.Add(new Choice(model, offered == null ? model : Word("page.models.gone", "{name} (not offered now)", "name", model)));
                }
                combo.SelectedIndex = index;
            }
            finally
            {
                choiceFilling = false;
            }
            SoftCombo chosen = combo;
            combo.SelectionChangeCommitted += delegate { PickModel(pool, chosen); };
            modelChoices.Add(combo);
            return combo;
        }

        /// A model picked, or none, sent against the generation the page read; the card then shows what holds.
        private void PickModel(string pool, SoftCombo combo)
        {
            var choice = combo.SelectedItem as Choice;
            if (choiceFilling || choice == null || advancedListing == null || busy > 0) return;
            string argument = "{\"pool\":" + Json.Escape(pool) + ",\"model\":" + (choice.Value.Length == 0 ? "null" : Json.Escape(choice.Value)) +
                              ",\"generation\":" + AdvancedGeneration() + "}";
            AdvancedCall("advanced-model-pick", argument, true, delegate(Dictionary<string, object> reply)
            {
                Dictionary<string, object> result = AdvancedResult(reply);
                advancedShown = null;
                if (AdvancedDone(result))
                    SetNote(advancedNote, Word("page.done.option", "{name} uses this from now on.", "name", AdvancedName(PoolSwitchId)));
                ReadAdvanced(null);
                if (!AdvancedDone(result)) TellAdvanced(KeptRefusal(Str(result, "refusal")));
            });
        }

        private void UpdateModelChoices(bool idle)
        {
            foreach (SoftCombo combo in modelChoices) combo.Enabled = idle && advancedListing != null && !modelsAsking;
        }
    }
}
