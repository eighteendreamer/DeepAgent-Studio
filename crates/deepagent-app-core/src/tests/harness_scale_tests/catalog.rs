use super::*;
use crate::mcp_runtime::attach_mcp_tools;
use crate::mcp_service::McpService;
use crate::skill_catalog_reminder::SkillCatalogSendState;
use deepagent_builtins::SkillTool;
use deepagent_skills::{frontmatter, Skill, SkillOrigin, SkillRegistry};
use deepagent_tools::{RiskLevel, Tool, ToolDescriptor, ToolOutput};
use serde_json::Value;

// Keep the answers and near neighbours fixed as the archive distractors grow.
const DOCS: &[(&str, &str)] = &[
    ("send_email", "Send an email attachment to a recipient"),
    ("search_email", "Search email messages by sender"),
    ("query_database", "Query a relational database with SQL"),
    ("backup_database", "Backup a relational database"),
    ("search_repository", "Search repository code by symbol"),
    ("search_document", "Search document text by keyword"),
    ("read_spreadsheet", "读取表格中的单元格"),
    ("write_spreadsheet", "写入表格中的单元格"),
    ("create_ticket", "Create a support ticket"),
    ("close_ticket", "Resolve a support ticket"),
    ("export_invoice", "Export invoice as a PDF"),
    ("export_report", "Export report as a spreadsheet"),
];

fn doc(n: usize) -> (String, String) {
    if let Some(&(id, desc)) = DOCS.get(n) {
        return (id.into(), desc.into());
    }
    let object = [
        "invoice", "email", "report", "document", "ticket", "database",
    ][n % 6];
    (
        format!("archive_{object}_{n:05}"),
        format!("Archive {object} records for team {n}"),
    )
}

fn schema(n: usize) -> Value {
    let key = if n == 8 {
        "escalationQueue"
    } else {
        "recordId"
    };
    json!({"type":"object","properties":{"filter":{"type":"object","properties":{
        (key):{"type":"string"}
    }}}})
}

struct HostTool(usize);
#[async_trait::async_trait]
impl Tool for HostTool {
    fn descriptor(&self) -> ToolDescriptor {
        let (name, description) = doc(self.0);
        ToolDescriptor {
            name,
            description,
            parameters: schema(self.0),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }
    fn should_defer(&self) -> bool {
        true
    }
    fn discovery_source(&self) -> Option<&str> {
        Some("Optional host tools")
    }
    async fn invoke(&self, _: Value) -> Result<ToolOutput> {
        panic!("catalog fixture only")
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Catalog {
    Host,
    Mcp(usize),
    Skills,
}

impl Catalog {
    fn id(self, n: usize) -> String {
        let id = doc(n).0;
        match self {
            Self::Mcp(servers) => {
                deepagent_mcp::namespaced_name(&format!("docs{}", n % servers), &id)
            }
            _ => id,
        }
    }

    pub(super) async fn register(
        self,
        n: usize,
        registry: &mut ToolRegistry,
    ) -> Option<(String, String)> {
        match self {
            Self::Host => {
                for i in 0..n {
                    registry.register(Arc::new(HostTool(i))).unwrap();
                }
                None
            }
            Self::Skills => {
                let mut skills = SkillRegistry::new();
                for i in 0..n {
                    let (id, desc) = doc(i);
                    let header = frontmatter::parse(&format!(
                        "---\nname: {id}\ndescription: {desc}\n---\nFixture"
                    ));
                    assert!(skills
                        .register(
                            Skill::from_frontmatter(&id, &header, SkillOrigin::Workspace).unwrap()
                        )
                        .is_none());
                }
                let settings = crate::settings::AppSettings::default();
                let block = SkillCatalogSendState::new()
                    .next_delta(&skills, &settings)
                    .unwrap();
                println!(
                    "P4 {}",
                    json!({"case":"skill_catalog","n":n,"chars":block.chars().count(),"budget":settings.skill_catalog_char_budget})
                );
                assert!(block.chars().count() <= settings.skill_catalog_char_budget);
                if n >= 1000 {
                    assert!(block.contains("skill_search"));
                }
                let tool = Arc::new(SkillTool::new(Arc::new(skills)));
                registry.register(Arc::new(tool.search_tool())).unwrap();
                registry.register(tool).unwrap();
                Some((
                    "deepagent.skill_catalog.0".into(),
                    crate::system_reminder::wrap(&block),
                ))
            }
            Self::Mcp(count) => {
                let mut servers = McpRegistry::new();
                let start = Instant::now();
                for server in 0..count {
                    let tools: Vec<_> = (server..n)
                        .step_by(count)
                        .map(|i| {
                            let (name, description) = doc(i);
                            json!({"name":name,"description":description,"inputSchema":schema(i)})
                        })
                        .collect();
                    let peer = deepagent_mcp::MockTransport::new()
                        .with_result("tools/list", json!({"tools":tools}));
                    let added = servers
                        .register_with_instructions(
                            &format!("docs{server}"),
                            Arc::new(McpClient::new(Arc::new(peer))),
                            Some(format!(
                                "Required constraint\n<!-- deepagent:guide -->\n{}",
                                "x".repeat(1024)
                            )),
                        )
                        .await
                        .unwrap();
                    assert_eq!(added, tools.len());
                }
                let list_us = start.elapsed().as_micros();
                let service = McpService::new(Arc::new(Database::open_in_memory().unwrap()));
                let start = Instant::now();
                let runtime = attach_mcp_tools(
                    registry,
                    Some(&service),
                    None,
                    Some(Arc::new(servers)),
                    None,
                )
                .unwrap();
                let block = runtime.instructions_block.unwrap();
                println!(
                    "P4 {}",
                    json!({"case":"mcp","n":n,"servers":count,"list_us":list_us,"attach_us":start.elapsed().as_micros()})
                );
                assert_eq!(block.matches("Required constraint").count(), count);
                assert!(!block.contains("xxxxxxxx"));
                Some(("deepagent.mcp_instructions".into(), block))
            }
        }
    }

    pub(super) async fn search(self, n: usize, registry: &ToolRegistry) {
        let skill = matches!(self, Self::Skills);
        let (tool, key) = if skill {
            ("skill_search", "id")
        } else {
            ("tool_search", "name")
        };
        let mut queries = vec![
            ("发送邮件", 0),
            ("search email sender", 1),
            ("查询数据库", 2),
            ("backup SQL database", 3),
            ("搜索仓库代码", 4),
            ("document keyword", 5),
            ("读取单元格", 6),
            ("写入表格", 7),
            ("create support ticket", 8),
            ("resolve ticket", 9),
            ("invoice pdf", 10),
            ("spreadsheet report", 11),
        ];
        if !skill {
            queries.push(("escalationQueue", 8));
        }
        let positives = queries.len();
        let mut top1 = 0;
        let mut top5 = 0;
        let mut wrong = 0;
        let mut false_positive = 0;
        let mut missed = vec![];
        let mut times = vec![];
        for (i, (query, target)) in queries
            .into_iter()
            .chain([("volcanology", 0), ("海洋潮汐", 0)])
            .enumerate()
        {
            let expected = self.id(target);
            let args = if skill {
                json!({"query":query,"limit":5})
            } else {
                json!({"query":query,"max_results":5})
            };
            let start = Instant::now();
            let output = registry
                .invoke(tool, args, &PermissionSet::developer(), false)
                .await
                .unwrap();
            times.push(start.elapsed().as_micros());
            assert!(output.ok);
            let matches = output.value["matches"].as_array().unwrap();
            assert!(matches.len() <= 5);
            if !skill {
                let loaded = output.value["loaded"].as_array().unwrap();
                assert_eq!(loaded.first(), matches.first().map(|v| &v[key]));
                assert!(loaded.len() <= 1);
            }
            if i >= positives {
                false_positive += usize::from(!matches.is_empty());
                continue;
            }
            let rank = matches.iter().position(|item| item[key] == expected);
            top5 += usize::from(rank.is_some());
            if rank == Some(0) {
                top1 += 1;
            } else {
                wrong += usize::from(!matches.is_empty());
                missed.push(json!({"index":i,"rank":rank.map(|r|r+1),"first":matches.first().map(|v|&v[key])}));
            }
        }
        times.sort_unstable();
        println!(
            "P4 {}",
            json!({"case":"search","kind":format!("{self:?}"),"n":n,"positive":positives,
            "top1":top1,"top5":top5,"wrong":wrong,"empty":positives-top1-wrong,"negative":2,
            "false_positive":false_positive,"misses":missed,"median_us":times[times.len()/2]})
        );
        assert_eq!(top5, positives);
        assert_eq!(top1, positives);
        assert_eq!(false_positive, 0);
        if !skill {
            let name = self.id(n - 1);
            let output = registry
                .invoke(
                    tool,
                    json!({"query":format!("select:{name}")}),
                    &PermissionSet::developer(),
                    false,
                )
                .await
                .unwrap();
            assert_eq!(output.value["loaded"], json!([name]));
        }
    }
}
