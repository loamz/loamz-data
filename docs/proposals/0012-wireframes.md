> **Superseded** with 0012; the new screens' wireframes are in their own briefs and proposals.

# 0012 wireframes: AI/ML

Boxes are the console. `[ ]` is a button or field, `( )` a tab, `▸` a menu item, `░░░` MLflow's own screen shown in the frame. Names are `catalog.schema.name`; owners are names, not ids.

## 1. The sidebar

```
┌──────────────────────┐
│ ◧ Loamz Data      ▭  │
│ 🔍 Search…   Ctrl P  │
│                      │
│ ▸ Workspace          │
│ ▸ Home               │
│ ▸ Catalog            │
│ ▸ Compute            │
│ SQL                  │
│ ▸ SQL editor …       │
│ DATA ENGINEERING     │
│ ▸ Jobs   ▸ Runs      │
│ AI/ML                │
│ ▸ Experiments        │
│ ▸ Models             │
│ ▸ Prompts            │
│ ▸ Functions          │
│ ▸ Agents             │   later: Playground, AI Gateway, Serving
│                      │
│ AN  Ana Test      ⌃  │
└──────────────────────┘
```

## 2. Experiments (list)

```
Experiments                                              [ Create experiment ▾ ]
(All) ( Agents ) ( Machine learning )
┌─────────────────────────────────────────────────────────────────────────────┐
│ 🔍 Filter experiments…        ( Recent | Owned by me | All )   ▥ columns    │
├─────────────────────────────────────────────────────────────────────────────┤
│ Name                        Type        Location        Created by  Modified │
│ ⚗ fare_model               ML          nyc.main        Ana Test    2 h ago  │
│ ⚗ support_agent            Agent       ai.main         Bob Rao     1 d ago  │
│ ⚗ churn_eval               Agent       ai.main         Ana Test    3 d ago  │
├─────────────────────────────────────────────────────────────────────────────┤
│ 3 of 3                                              ‹ Prev   Next ›  25/page │
└─────────────────────────────────────────────────────────────────────────────┘
 Row click → section 4.  Row menu ⋯: Permissions · Rename · Delete
```

Empty state (nothing yet):

```
            ⚗  No experiments yet
   Made with the MLflow client. Copy this to start:
   ┌───────────────────────────────────────────────────────┐
   │ import mlflow                                         │
   │ mlflow.set_tracking_uri("https://…/api/v1/…/mlflow")  │
   │ mlflow.set_experiment("catalog.schema.my_experiment") │
   └───────────────────────────────────────────────────────┘                [ Copy ]
                          [ Create experiment ]
```

## 3. Create experiment (dialog)

```
┌────────────────────────────────────────────────┐
│ Create experiment                           ✕ │
│                                                │
│ Name      [ catalog ▾ ] . [ schema ▾ ] . [ __ ]│
│ Kind      (●) Machine learning  ( ) Agent      │
│           Agent experiments open on Traces.    │
│                                                │
│                       [ Cancel ]  [ Create ]   │
└────────────────────────────────────────────────┘
 Needs CREATE EXPERIMENT on the schema. Without it the schema is not offered.
```

## 4. An experiment, opened (Machine learning)

```
← Back
┌──────────────┬───────────────────────────────────────────────────────────────┐
│ ▸ Runs       │ ░ Experiments › nyc.main.fare_model › Training runs        ░ │
│   Models     │ ░ [☰][📈][▦] 🔍 metrics.rmse < 1 …   All time ▾  State ▾   ░ │
│   Traces     │ ░ ┌───────────────────────────────────────────────────────┐ ░ │
│              │ ░ │ ☐ Run name   Created   Duration   Source   Models     │ ░ │
│              │ ░ │ ☐ gbm-d8     44 m ago  7.0 min    train.py            │ ░ │
│              │ ░ └───────────────────────────────────────────────────────┘ ░ │
└──────────────┴───────────────────────────────────────────────────────────────┘
                                                          [ Permissions ] (top right of the console bar)
```

Agent experiment: the menu is `Overview · Traces · Evaluation runs · Runs` and it opens on Traces.

## 5. Models (list)

```
Registered models                                          [ Register model ]
┌─────────────────────────────────────────────────────────────────────────────┐
│ 🔍 Search models…                        ( Owned by me )                    │
├─────────────────────────────────────────────────────────────────────────────┤
│ Name              Location     Latest   Aliases        Owner       Modified │
│ ▣ churn_model     nyc.main     v4       prod→v3        Ana Test    1 h ago  │
│ ▣ fare_gbm        nyc.main     v2       —              Bob Rao     2 d ago  │
└─────────────────────────────────────────────────────────────────────────────┘
 Row click → MLflow's model page in the frame (no menu beside it).  ⋯: Set alias · Permissions · Delete
```

## 6. A model, opened

```
← Back                                      [ Set alias ]  [ Permissions ]
┌──────────────────────────────────────────────────────────────────────────┐
│ ░ Models › nyc.main.churn_model                                         ░ │
│ ░ Versions  ┌─────────────────────────────────────────────────────────┐ ░ │
│ ░           │ v4  Ready   1 h ago   run gbm-d8            prod?       │ ░ │
│ ░           │ v3  Ready   2 d ago   run gbm-d5            prod        │ ░ │
│ ░           └─────────────────────────────────────────────────────────┘ ░ │
└──────────────────────────────────────────────────────────────────────────┘
 Set alias (ours): [ alias name ] [ version ▾ ] [ Save ]  — the frame cannot write.
```

## 7. Prompts (list)

```
Prompts                                                    [ Create prompt ]
│ 🔍 Search prompts…                       ( Owned by me )                    │
│ Name              Location   Latest   Aliases        Owner       Modified   │
│ ✦ answer_style    ai.main    v6       production→v5  Ana Test    3 h ago    │
 Row click → MLflow's prompt page in the frame.  ⋯: Set alias · Permissions · Delete
```

## 8. Permissions (dialog, from any object)

```
┌──────────────────────────────────────────────────┐
│ Permissions: nyc.main.fare_model              ✕ │
│                                                  │
│ Who             Can                              │
│ Ana Test        Owner                            │
│ data-science    Edit      ▾            [ remove ]│
│ Bob Rao         View      ▾            [ remove ]│
│                                                  │
│ [ Add person or group ]  [ Can: View ▾ ] [ Add ] │
└──────────────────────────────────────────────────┘
 The same grants as the Catalog page. A person with no right here sees nothing of it (404).
```

## 9. Functions (list)

```
Functions                                                  [ Create function ]
│ 🔍 Filter functions…                     ( Owned by me )                    │
│ Name             Location   Used as tool by   Owner       Modified          │
│ ƒ clean_trips    nyc.main   support_agent     Ana Test    5 h ago           │
 Row click → our function page: code, arguments, who may call it, recent calls.
```

## 10. Agents (page)

```
Agents                                                   [ Connect agents ]
( Agents ) ( Tools )
┌─────────────────────────────────────────────────────────────────────────────┐
│ Loamz Agents is connected: agents may act for people here.       ● Connected │
│                                                                             │
│ Agent            Acts for        Tools               Last call               │
│ support_agent    Bob Rao         clean_trips, sql    2 min ago               │
└─────────────────────────────────────────────────────────────────────────────┘
 Not connected → a short explanation and a [ Connect ] button (the client name the server trusts).
```

## 11. Later (not in the beta scope)

```
Playground   chat with an allowed model, add tools        needs the gateway
AI Gateway   endpoints · usage · budgets                  needs a place for provider keys
Serving      model endpoints                              later
```
