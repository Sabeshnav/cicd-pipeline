// CI pipeline for demo-app.
//   git push -> Test -> Build image -> Push to localhost:5001 -> bump image.tag in demo-manifests (Helm values.yaml)
// Argo CD (next step) watches demo-app-manifests and deploys the new tag.

pipeline {
    agent any

    options {
        timestamps()
        disableConcurrentBuilds()
        buildDiscarder(logRotator(numToKeepStr: '20'))
    }

    // Check GitHub for new commits every minute (GitHub can't send webhooks to localhost).
    // Takes effect after the first manual run.
    triggers {
        pollSCM('* * * * *')
    }

    environment {
        REGISTRY = 'localhost:5001'
        IMAGE    = "${REGISTRY}/demo-app"
        // MANIFESTS_REPO_URL comes from Jenkins global config (jenkins/casc.yaml)
    }

    stages {
        stage('Version') {
            steps {
                script {
                    // The short git commit id becomes the image tag and APP_VERSION.
                    env.TAG = sh(script: 'git rev-parse --short HEAD', returnStdout: true).trim()
                }
                echo "Building demo-app version ${env.TAG}"
            }
        }

        stage('Test') {
            steps {
                // Runs `cargo test` inside the Dockerfile's "test" stage.
                // If any test fails, the pipeline stops here and nothing is built or deployed.
                sh 'docker build --target test --progress=plain -t demo-app-test:${TAG} .'
            }
        }

        stage('Build image') {
            steps {
                sh 'docker build --build-arg APP_VERSION=${TAG} -t ${IMAGE}:${TAG} .'
            }
        }

        stage('Push image') {
            steps {
                sh 'docker push ${IMAGE}:${TAG}'
            }
        }

        stage('Update manifests') {
            steps {
                withCredentials([usernamePassword(credentialsId: 'github-token',
                                                  usernameVariable: 'GIT_USER',
                                                  passwordVariable: 'GIT_TOKEN')]) {
                    // The credential helper hands the token to git without putting it in URLs or logs.
                    sh '''
                        set -e
                        AUTH='!f() { echo "username=$GIT_USER"; echo "password=$GIT_TOKEN"; }; f'

                        rm -rf manifests
                        git -c credential.helper="$AUTH" clone --depth 1 "$MANIFESTS_REPO_URL" manifests
                        cd manifests

                        # demo-manifests is a Helm chart: the image tag lives in values.yaml ("  tag: ...")
                        sed -i -E 's#^  tag: .*#  tag: "'"$TAG"'"#' values.yaml
                        grep -q "^  tag: \\"$TAG\\"" values.yaml || { echo "Failed to set image.tag in values.yaml"; exit 1; }
                        git --no-pager diff

                        if git diff --quiet; then
                            echo "Manifests already at ${TAG}, nothing to commit."
                            exit 0
                        fi

                        git -c user.name="Jenkins" -c user.email="jenkins@localhost" commit -am "deploy: demo-app ${TAG}"
                        git -c credential.helper="$AUTH" push origin HEAD:main
                    '''
                }
            }
        }
    }

    post {
        always {
            sh 'docker image rm demo-app-test:${TAG} >/dev/null 2>&1 || true'
        }
        success {
            echo "Pushed ${IMAGE}:${TAG} and updated demo-app-manifests."
        }
        failure {
            echo 'Pipeline failed: nothing was pushed or deployed.'
        }
    }
}
